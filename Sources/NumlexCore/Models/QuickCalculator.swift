import Foundation

/// The global shortcut that opens the quick calculator from any app: any
/// physical key with modifiers, recorded in Settings. The key is stored as
/// its layout-independent virtual key code, so the shortcut keeps working
/// when the keyboard layout changes; `keyLabel` is only what Settings
/// shows. `.off` registers nothing. Additive app-global preference,
/// failure-proof on decode and never part of `.nlx`; the payload version
/// stays 2.
public struct QuickCalculatorShortcut: Codable, Equatable, Sendable {
    /// The virtual key code (`kVK_*`); `nil` = no shortcut.
    public var keyCode: UInt16?
    public var command: Bool
    public var option: Bool
    public var control: Bool
    public var shift: Bool
    /// The key's name as Settings shows it, e.g. `N`, `Space`, `F5`.
    public var keyLabel: String

    public init(keyCode: UInt16?, command: Bool = false, option: Bool = false,
                control: Bool = false, shift: Bool = false, keyLabel: String) {
        self.keyCode = keyCode
        self.command = command
        self.option = option
        self.control = control
        self.shift = shift
        self.keyLabel = String(keyLabel.prefix(QuickCalculatorShortcut.maxLabelLength))
    }

    public static let off = QuickCalculatorShortcut(keyCode: nil, keyLabel: "")
    /// ⌥⌘N (`kVK_ANSI_N` = 45).
    public static let `default` = QuickCalculatorShortcut(keyCode: 45, command: true,
                                                         option: true, keyLabel: "N")
    static let maxLabelLength = 12

    /// The virtual key codes of F1–F20, the only keys that may be a
    /// shortcut without ⌘, ⌥ or ⌃.
    public static let functionKeyCodes: Set<UInt16> = [
        122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111,
        105, 107, 113, 106, 64, 79, 80, 90,
    ]

    public var isOff: Bool { keyCode == nil }

    /// A shortcut that cannot swallow ordinary typing: it needs ⌘, ⌥ or
    /// ⌃ (Shift alone is not enough), unless the key is a function key.
    public var isValid: Bool {
        guard let keyCode else { return true }
        guard keyCode < 128, !keyLabel.isEmpty else { return false }
        return command || option || control || Self.functionKeyCodes.contains(keyCode)
    }

    /// The menu glyphs in the standard macOS order (⌃⌥⇧⌘), e.g. `⌥⌘N`.
    /// `nil` when off, which the app names in the user's language.
    public var symbols: String? {
        guard !isOff else { return nil }
        return (control ? "⌃" : "") + (option ? "⌥" : "") + (shift ? "⇧" : "")
            + (command ? "⌘" : "") + keyLabel
    }

    // Stored as `{"keyCode":45,"command":true,...,"key":"N"}` or
    // `{"off":true}`. The earlier fixed choices were plain strings and
    // still decode; anything unreadable or invalid becomes the default.
    private enum CodingKeys: String, CodingKey {
        case off, keyCode, command, option, control, shift, key
    }

    public init(from decoder: Decoder) throws {
        if let raw = try? decoder.singleValueContainer().decode(String.self) {
            self = Self.legacy(raw)
            return
        }
        let c = try decoder.container(keyedBy: CodingKeys.self)
        if (try? c.decodeIfPresent(Bool.self, forKey: .off)) == true {
            self = .off
            return
        }
        guard let code = try? c.decode(UInt16.self, forKey: .keyCode),
              let label = try? c.decode(String.self, forKey: .key) else {
            self = .default
            return
        }
        func flag(_ key: CodingKeys) -> Bool { ((try? c.decodeIfPresent(Bool.self, forKey: key)) ?? nil) ?? false }
        let decoded = QuickCalculatorShortcut(keyCode: code, command: flag(.command),
                                              option: flag(.option), control: flag(.control),
                                              shift: flag(.shift), keyLabel: label)
        self = decoded.isValid ? decoded : .default
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        guard let keyCode else {
            try c.encode(true, forKey: .off)
            return
        }
        try c.encode(keyCode, forKey: .keyCode)
        try c.encode(command, forKey: .command)
        try c.encode(option, forKey: .option)
        try c.encode(control, forKey: .control)
        try c.encode(shift, forKey: .shift)
        try c.encode(keyLabel, forKey: .key)
    }

    /// The fixed choices of the first quick calculator builds.
    static func legacy(_ raw: String) -> QuickCalculatorShortcut {
        switch raw {
        case "off": .off
        case "optionSpace": QuickCalculatorShortcut(keyCode: 49, option: true, keyLabel: "Space")
        case "shiftOptionSpace":
            QuickCalculatorShortcut(keyCode: 49, option: true, shift: true, keyLabel: "Space")
        case "shiftCommandSpace":
            QuickCalculatorShortcut(keyCode: 49, command: true, shift: true, keyLabel: "Space")
        default: .default
        }
    }
}

/// Where the quick calculator panel opens. Additive app-global
/// preference, failure-proof on decode (unknown → `remembered`).
public enum QuickCalculatorPlacement: String, Codable, CaseIterable, Sendable, Equatable {
    /// Where the user last dragged it, else the default place.
    case remembered
    /// Always the center of the screen with the pointer; drags last only
    /// until the panel closes.
    case centered

    /// The Settings picker order.
    public static let uiOrder: [QuickCalculatorPlacement] = [.remembered, .centered]

    public static func resolve(_ raw: String?) -> QuickCalculatorPlacement {
        guard let raw, let v = QuickCalculatorPlacement(rawValue: raw) else { return .remembered }
        return v
    }

    /// The panel origin that centers `panelSize` in `visibleFrame`,
    /// rounded to whole points.
    public static func centeredOrigin(panelSize: CGSize, visibleFrame: CGRect) -> CGPoint {
        CGPoint(x: (visibleFrame.midX - panelSize.width / 2).rounded(),
                y: (visibleFrame.midY - panelSize.height / 2).rounded())
    }
}

/// Alignment while the user drags the quick calculator panel: near the
/// horizontal or vertical center of the screen it snaps exactly onto that
/// center line, and the app draws the guide.
public enum QuickCalculatorSnap {
    /// How close (points) the panel's center must come to a center line
    /// to snap onto it.
    public static let threshold: Double = 12

    public struct Result: Equatable, Sendable {
        public let origin: CGPoint
        /// The panel is on the screen's vertical center line.
        public let centeredX: Bool
        /// The panel is on the screen's horizontal center line.
        public let centeredY: Bool
    }

    public static func snap(origin: CGPoint, panelSize: CGSize, visibleFrame: CGRect,
                            threshold: Double = QuickCalculatorSnap.threshold) -> Result {
        let centered = QuickCalculatorPlacement.centeredOrigin(panelSize: panelSize,
                                                               visibleFrame: visibleFrame)
        let snapX = abs(origin.x - centered.x) <= threshold
        let snapY = abs(origin.y - centered.y) <= threshold
        return Result(origin: CGPoint(x: snapX ? centered.x : origin.x,
                                      y: snapY ? centered.y : origin.y),
                      centeredX: snapX, centeredY: snapY)
    }
}

/// Where the user dragged the quick calculator panel: its bottom-left
/// origin in global screen coordinates. Additive app-global preference;
/// a missing, malformed or non-finite value decodes to `nil` (the panel
/// opens at its default place).
public struct QuickCalculatorPosition: Codable, Equatable, Sendable {
    public var x: Double
    public var y: Double

    public init?(x: Double, y: Double) {
        guard x.isFinite, y.isFinite else { return nil }
        self.x = x
        self.y = y
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let x = try c.decode(Double.self, forKey: .x)
        let y = try c.decode(Double.self, forKey: .y)
        guard x.isFinite, y.isFinite else {
            throw DecodingError.dataCorruptedError(forKey: .x, in: c,
                                                   debugDescription: "non-finite position")
        }
        self.x = x
        self.y = y
    }

    private enum CodingKeys: String, CodingKey { case x, y }

    /// The saved origin, only when the whole panel at that origin lies
    /// inside one of the screens' visible frames (a display was removed
    /// or rearranged → `nil`, and the panel opens at its default place).
    public static func usableOrigin(_ saved: QuickCalculatorPosition?,
                                    panelSize: CGSize,
                                    visibleFrames: [CGRect]) -> CGPoint? {
        guard let saved else { return nil }
        let rect = CGRect(x: saved.x, y: saved.y,
                          width: panelSize.width, height: panelSize.height)
        guard visibleFrames.contains(where: { $0.contains(rect) }) else { return nil }
        return rect.origin
    }
}

/// The answer the quick calculator shows for one line of input.
public struct QuickCalculationResult: Equatable, Sendable {
    /// What the answer area shows: the answer, a quiet status such as
    /// `Rates unavailable`, or `nil` for nothing.
    public let display: String?
    /// What Return copies: the same full-precision text as the answer
    /// column's Copy Answer. `nil` when there is no answer (a status is
    /// never copied).
    public let copyText: String?

    public init(display: String?, copyText: String?) {
        self.display = display
        self.copyText = copyText
    }

    public static let empty = QuickCalculationResult(display: nil, copyText: nil)
}

/// The quick calculator's evaluation: ONE line resolved through the same
/// `resolveSheet` pass and the same contexts a sheet uses, so `120 € in $`
/// gives exactly the answer a sheet line would. Pure: no store, sheet,
/// clipboard or network access.
public enum QuickCalculation {
    /// Longest accepted input, in characters. Longer text is cut, so a
    /// huge paste can never stall the panel.
    public static let maxInputLength = 1_000

    /// The single logical line evaluated for `input`: line breaks become
    /// spaces and the text is capped at `maxInputLength`.
    public static func normalizedLine(_ input: String) -> String {
        let flat = input.replacingOccurrences(of: "\r\n", with: " ")
            .replacingOccurrences(of: "\n", with: " ")
            .replacingOccurrences(of: "\r", with: " ")
        return String(flat.prefix(maxInputLength))
    }

    public static func evaluate(
        _ input: String,
        rates: Rates,
        decimalPlaces: Int,
        language: AppLanguage,
        now: Date = Date(),
        calendar: Calendar = .current,
        constants: [UserConstant] = [],
        weather: WeatherContext = .empty,
        geo: GeoContext = .empty,
        context: NumberFormatContext = .legacy,
        unitContext: UnitContext = .builtIns,
        preferences: TemporalPreferences = .defaults,
        financial: FinancialContext = .defaults,
        presentation: NumberPresentationPreferences = .defaults,
        localUnits: LocalUnitSystem? = nil
    ) -> QuickCalculationResult {
        let line = normalizedLine(input)
        guard !line.trimmingCharacters(in: .whitespaces).isEmpty else { return .empty }
        let resolved = resolveSheet(
            content: line, lineIDs: [UUID()], references: [],
            rates: rates, decimalPlaces: decimalPlaces,
            now: now, calendar: calendar, constants: constants,
            weather: weather, geo: geo, context: context,
            unitContext: unitContext, preferences: preferences,
            financial: financial, random: nil, localUnits: localUnits)
        guard let result = resolved.lines.first?.result else { return .empty }
        if let status = AnswerDisplay.statusText(for: result, language: language) {
            return QuickCalculationResult(display: status, copyText: nil)
        }
        let text = AnswerDisplay.text(for: result, decimalPlaces: decimalPlaces,
                                      context: context, prefs: presentation)
        return QuickCalculationResult(display: text, copyText: text)
    }
}
