import Foundation

public struct StorePayload: Codable {
    public var sheets: [Sheet]
    public var selectedIndex: Int
    public var settings: AppSettings
    public var version: Int
    /// r39: one-level sidebar folders in sidebar order. Additive: pre-r39
    /// payloads without the key decode to [], and a malformed field must
    /// not discard the rest of the store.
    public var folders: [SheetFolder]

    /// r19: content in v2 stores is stored EXACTLY as typed/transformed
    /// by the user's own input preferences; loading never rewrites it.
    /// v1 stores (pre-r19) get one legacy canonicalization pass at load.
    public static let currentVersion = 2
    public init(sheets: [Sheet], selectedIndex: Int, settings: AppSettings, version: Int = 1,
                folders: [SheetFolder] = []) {
        self.sheets = sheets
        self.selectedIndex = selectedIndex
        self.settings = settings
        self.version = version
        self.folders = folders
    }

    /// Backward-compatible decode: pre-r39 payloads have no `folders`
    /// key at all and decode to []. A malformed `folders` field (wrong
    /// type or shape) falls back to [] instead of failing the decoding
    /// of the otherwise valid store. Key-by-key, like the other
    /// additive fields; version stays 2 (no migration, no rewrite).
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        sheets = try c.decode([Sheet].self, forKey: .sheets)
        selectedIndex = try c.decode(Int.self, forKey: .selectedIndex)
        settings = try c.decode(AppSettings.self, forKey: .settings)
        version = try c.decode(Int.self, forKey: .version)
        folders = (try? c.decodeIfPresent([SheetFolder].self, forKey: .folders)) ?? []
    }
}

/// Why the store could not simply be opened.
public enum StoreIssue: Equatable, Sendable {
    /// Part of the store did not decode. Its exact bytes are kept in
    /// `backup`; whatever was readable is in the payload.
    case recovered(backup: URL)
    /// The store exists but could not be read, or its bytes could not be
    /// preserved. Nothing may be written over it.
    case unreadable
}

/// The outcome of opening the store for a writing session.
public struct OpenedStore {
    public let payload: StorePayload?
    public let issue: StoreIssue?
    /// Whether saving is safe: never when the only copy of the user's
    /// data is a file this session could not read or preserve.
    public var mayWrite: Bool { issue != .unreadable }
}

/// One array element that may fail to decode without failing the array.
struct Attempt<T: Decodable>: Decodable {
    let value: T?
    init(from decoder: Decoder) throws { value = try? T(from: decoder) }
}

/// The element-by-element decode of a store whose strict decode failed:
/// one damaged sheet costs that sheet, damaged settings cost the settings.
private struct SalvagedStore: Decodable {
    let payload: StorePayload?

    private enum CodingKeys: String, CodingKey {
        case sheets, selectedIndex, settings, version, folders
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let sheets = ((try? c.decode([Attempt<Sheet>].self, forKey: .sheets)) ?? [])
            .compactMap(\.value)
        guard !sheets.isEmpty else { payload = nil; return }
        payload = StorePayload(
            sheets: sheets,
            selectedIndex: (try? c.decode(Int.self, forKey: .selectedIndex)) ?? 0,
            settings: (try? c.decode(AppSettings.self, forKey: .settings)) ?? .defaults,
            // An unreadable version must never trigger the v1 rewrite.
            version: (try? c.decode(Int.self, forKey: .version)) ?? StorePayload.currentVersion,
            folders: ((try? c.decode([Attempt<SheetFolder>].self, forKey: .folders)) ?? [])
                .compactMap(\.value))
    }
}

public enum Persistence {
    /// r77b: isolated-data override for validation launches. The launch
    /// argument `--data-dir <path>` (or the `NUMLEX_DATA_DIR`
    /// environment variable) redirects the ENTIRE data directory
    /// (store and every cached data file the app keeps beside it) to
    /// the given path, so an instrumented validation instance can run
    /// against a temporary fixture without ever touching the user's
    /// real Application Support. Inert unless explicitly passed —
    /// normal launches always use the standard user-location folder.
    public static let dataDirOverride: URL? = {
        let args = CommandLine.arguments
        if let i = args.firstIndex(of: "--data-dir"), i + 1 < args.count {
            return URL(fileURLWithPath: args[i + 1], isDirectory: true)
        }
        if let env = ProcessInfo.processInfo.environment["NUMLEX_DATA_DIR"],
           !env.isEmpty {
            return URL(fileURLWithPath: env, isDirectory: true)
        }
        return nil
    }()

    /// The canonical data-directory LOCATION (see `dataDirOverride`): the
    /// standard user-location folder, or the explicit validation override
    /// directory. Pure path resolution — never creates anything.
    public static func dataDirectoryLocation() -> URL {
        if let override = dataDirOverride { return override }
        let base = FileManager.default
            .urls(for: .applicationSupportDirectory, in: .userDomainMask).first!
        return base.appendingPathComponent("Numlex", isDirectory: true)
    }

    /// The one data directory every persisted artifact lives in.
    ///
    /// `createIfNeeded: false` is what the r97 first-launch check uses: the
    /// welcome decision must be taken BEFORE anything creates or loads the
    /// directory, or "does this directory exist / does it already carry
    /// artifacts" would be answered by the app's own side effects.
    public static func dataDirectory(createIfNeeded: Bool = true) -> URL {
        let dir = dataDirectoryLocation()
        if createIfNeeded {
            try? FileManager.default.createDirectory(at: dir,
                                                     withIntermediateDirectories: true)
        }
        return dir
    }

    public static func appSupportURL() -> URL {
        storeURL(in: dataDirectory())
    }

    /// The store file inside an explicit directory (used by the first-launch
    /// policy tests; the app itself always uses `appSupportURL()`).
    public static func storeURL(in directory: URL) -> URL {
        directory.appendingPathComponent("store.json")
    }

    public static func load() -> StorePayload? {
        load(from: dataDirectory())
    }

    public static func load(from directory: URL) -> StorePayload? {
        guard let data = try? Data(contentsOf: storeURL(in: directory)) else { return nil }
        return try? JSONDecoder().decode(StorePayload.self, from: data)
    }

    @discardableResult
    public static func save(_ payload: StorePayload) -> Bool {
        save(payload, to: dataDirectory())
    }

    @discardableResult
    public static func save(_ payload: StorePayload, to directory: URL) -> Bool {
        guard let data = try? JSONEncoder().encode(payload) else { return false }
        do {
            try data.write(to: storeURL(in: directory), options: .atomic)
            return true
        } catch {
            return false
        }
    }

    // MARK: - Guarded open

    public static func open() -> OpenedStore {
        open(in: dataDirectory())
    }

    /// Opens the store for a session that is going to write it back.
    ///
    /// `load` answers "is there a complete valid payload" and nothing
    /// else. A session that treated its nil as "no data yet" would replace
    /// every sheet with the demo content on the next save, so the session
    /// opens the store here instead:
    /// - no file: a new install, nothing to protect;
    /// - a complete payload: used as is, nothing is written;
    /// - an incomplete or damaged file: its exact bytes are preserved
    ///   beside it FIRST, then everything that still decodes is used;
    /// - a file that cannot be read, or whose bytes cannot be preserved:
    ///   the session may not write the store at all.
    public static func open(in directory: URL) -> OpenedStore {
        let url = storeURL(in: directory)
        let data: Data
        do {
            data = try Data(contentsOf: url)
        } catch {
            return isMissing(error)
                ? OpenedStore(payload: nil, issue: nil)
                : OpenedStore(payload: nil, issue: .unreadable)
        }
        if let payload = try? JSONDecoder().decode(StorePayload.self, from: data) {
            return OpenedStore(payload: payload, issue: nil)
        }
        let salvaged = (try? JSONDecoder().decode(SalvagedStore.self, from: data))?.payload
        guard let backup = preserve(data, in: directory) else {
            return OpenedStore(payload: salvaged, issue: .unreadable)
        }
        return OpenedStore(payload: salvaged, issue: .recovered(backup: backup))
    }

    private static func isMissing(_ error: Error) -> Bool {
        let e = error as NSError
        if e.domain == NSCocoaErrorDomain, e.code == NSFileReadNoSuchFileError { return true }
        return e.domain == NSPOSIXErrorDomain && e.code == Int(ENOENT)
    }

    /// Writes `data` to a fresh `store-backup-*.json` beside the store and
    /// verifies it. An existing backup with the same bytes is reused, so
    /// repeated launches never pile up copies. nil = not preserved.
    private static func preserve(_ data: Data, in directory: URL) -> URL? {
        let manager = FileManager.default
        let existing = (try? manager.contentsOfDirectory(at: directory,
                                                         includingPropertiesForKeys: nil)) ?? []
        for url in existing where url.lastPathComponent.hasPrefix("store-backup-") {
            if (try? Data(contentsOf: url)) == data { return url }
        }
        let stamp = DateFormatter()
        stamp.locale = Locale(identifier: "en_US_POSIX")
        stamp.dateFormat = "yyyyMMdd-HHmmss"
        let name = "store-backup-\(stamp.string(from: Date()))"
        for attempt in 1...100 {
            let suffix = attempt == 1 ? "" : "-\(attempt)"
            let url = directory.appendingPathComponent("\(name)\(suffix).json")
            guard !manager.fileExists(atPath: url.path) else { continue }
            do {
                try data.write(to: url, options: .withoutOverwriting)
            } catch {
                return nil
            }
            return (try? Data(contentsOf: url)) == data ? url : nil
        }
        return nil
    }
}
