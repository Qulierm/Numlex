import Foundation

/// The global shortcut that opens the quick calculator from any app.
/// A finite set, so the app never registers an arbitrary combination and
/// the Settings picker cannot store a value the app cannot honour.
/// Additive app-global preference, failure-proof on decode and never part
/// of `.nlx`; `StorePayload.currentVersion` stays 2.
public enum QuickCalculatorShortcut: String, Codable, CaseIterable, Sendable, Equatable {
    case off
    case commandOptionN
    case optionSpace
    case shiftOptionSpace
    case shiftCommandSpace

    /// The Settings picker order.
    public static let uiOrder: [QuickCalculatorShortcut] = [
        .commandOptionN, .optionSpace, .shiftOptionSpace, .shiftCommandSpace, .off,
    ]

    public static let `default`: QuickCalculatorShortcut = .commandOptionN

    /// The key pressed with the modifiers.
    public enum Key: Sendable, Equatable {
        case space
        case n
    }

    /// The key of the shortcut (`nil` = no shortcut).
    public var key: Key? {
        switch self {
        case .off: nil
        case .commandOptionN: .n
        case .optionSpace, .shiftOptionSpace, .shiftCommandSpace: .space
        }
    }

    public static func resolve(_ raw: String?) -> QuickCalculatorShortcut {
        guard let raw, let v = QuickCalculatorShortcut(rawValue: raw) else { return .default }
        return v
    }

    /// The modifier keys held with Space (`nil` = no shortcut).
    public var modifiers: (command: Bool, option: Bool, shift: Bool)? {
        switch self {
        case .off: nil
        case .commandOptionN: (true, true, false)
        case .optionSpace: (false, true, false)
        case .shiftOptionSpace: (false, true, true)
        case .shiftCommandSpace: (true, false, true)
        }
    }

    /// The menu glyphs in the standard macOS order (⌃⌥⇧⌘), e.g. `⌥⌘N`.
    /// `nil` for `off`, which the app names in the user's language.
    public var symbols: String? {
        guard let m = modifiers, let key else { return nil }
        let name = key == .n ? "N" : "Space"
        return (m.option ? "⌥" : "") + (m.shift ? "⇧" : "") + (m.command ? "⌘" : "") + name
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
