import Foundation

/// r21: user-chosen font design for notebook text. Finite native system
/// designs only — every entry maps 1:1 to an `NSFont` system design AND
/// a SwiftUI `Font.Design`, so the editor (TextKit), the answer column
/// and the settings preview always render the same face with the same
/// metrics (line-height and baseline math run on the real font).
/// Persistent raw values are stable strings; decoding an unknown value
/// falls back to `.system` instead of failing the whole store.
public enum StylingFontDesign: String, CaseIterable, Sendable, Equatable, Codable {
    case system
    case rounded
    case serif
    case monospaced

    public init(from decoder: Decoder) throws {
        let raw = try decoder.singleValueContainer().decode(String.self)
        guard let known = StylingFontDesign(rawValue: raw) else {
            throw DecodingError.dataCorrupted(.init(codingPath: decoder.codingPath,
                debugDescription: "unknown font design '\(raw)'"))
        }
        self = known
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.singleValueContainer()
        try c.encode(rawValue)
    }
}

/// r21: one finite color choice for a notebook role. Every case is a
/// deterministic sRGB swatch (see the app-side palette resolver, which
/// owns the exact channel values); `standardText` is the editor's fixed
/// base text. The money-marker, answer-token and caret colors are NOT
/// part of this set — they stay fixed by design. Unknown raw values fall
/// back to the role default.
///
/// Rebrand (December 2026): five swatches. The former `blue` merged into
/// `cyan`, `pinkPurple` and `moneyPurple` merged into `purple`, and
/// `silver` is new. Stores written before the rebrand are translated once
/// on decode by `LegacyRoleColor` (see `StylingPreferences`).
public enum RoleColorChoice: String, CaseIterable, Sendable, Equatable, Codable {
    case standardText
    case cyan
    case green
    case purple
    case silver

    public init(from decoder: Decoder) throws {
        let raw = try decoder.singleValueContainer().decode(String.self)
        guard let known = RoleColorChoice(rawValue: raw) else {
            throw DecodingError.dataCorrupted(.init(codingPath: decoder.codingPath,
                debugDescription: "unknown role color '\(raw)'"))
        }
        self = known
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.singleValueContainer()
        try c.encode(rawValue)
    }
}

/// Rebrand (December 2026): translation of a pre-rebrand stored role
/// color. Pure and deterministic, so decoding the same old store always
/// yields the same result.
///
/// 1. A role that still holds its OLD factory default gets its NEW
///    factory default. Old stores write every role explicitly, so this is
///    the only way to tell "never changed" from "chose it": without it,
///    every untouched comments role ("blue") would become cyan like the
///    numbers.
/// 2. Any other known old value maps to its successor: blue → cyan,
///    pinkPurple/moneyPurple → purple, the rest unchanged.
/// 3. A missing or unknown value gets the new default.
///
/// Custom per-role colors are stored separately and never pass through
/// here, so they are always kept.
public enum LegacyRoleColor {
    /// The factory defaults before the rebrand, by role, as raw values.
    public static func oldDefault(for role: SyntaxColorRole) -> String {
        switch role {
        case .numbers: "cyan"
        case .variables: "green"
        case .units: "pinkPurple"
        case .comments: "blue"
        case .operators, .specifiers, .headings, .labels: "standardText"
        }
    }

    /// The successor of a known pre-rebrand raw value (`nil` = unknown).
    public static func successor(of raw: String) -> RoleColorChoice? {
        switch raw {
        case "standardText": .standardText
        case "cyan", "blue": .cyan
        case "green": .green
        case "pinkPurple", "moneyPurple": .purple
        default: nil
        }
    }

    /// The new choice for one role of a pre-rebrand store.
    public static func migrate(_ raw: String?, for role: SyntaxColorRole) -> RoleColorChoice {
        let newDefault = StylingPreferences.defaults.presetChoice(for: role)
        guard let raw, raw != oldDefault(for: role) else { return newDefault }
        return successor(of: raw) ?? newDefault
    }
}

/// r89: the eight USER-CONFIGURABLE notebook syntax roles, in the same
/// order the settings lists them. Each role maps to exactly one preset
/// field on `StylingPreferences` (via `presetKeyPath`) and one custom
/// slot on `CustomSyntaxColors` (via `customKeyPath`), so model, palette
/// and UI share ONE role enumeration instead of eight parallel switches.
/// Fixed roles (money marker, hash marker, caret, answer tokens,
/// highlight fills) are deliberately absent.
public enum SyntaxColorRole: String, CaseIterable, Sendable, Equatable, Codable {
    case numbers
    case operators
    case variables
    case units
    case specifiers
    case headings
    case comments
    case labels

    /// The preset-choice field this role owns on `StylingPreferences`.
    public var presetKeyPath: WritableKeyPath<StylingPreferences, RoleColorChoice> {
        switch self {
        case .numbers: \.numbers
        case .operators: \.operators
        case .variables: \.variables
        case .units: \.units
        case .specifiers: \.specifiers
        case .headings: \.headings
        case .comments: \.comments
        case .labels: \.labels
        }
    }

    /// The custom-color slot this role owns on `CustomSyntaxColors`.
    public var customKeyPath: WritableKeyPath<CustomSyntaxColors, SyntaxSRGBColor?> {
        switch self {
        case .numbers: \.numbers
        case .operators: \.operators
        case .variables: \.variables
        case .units: \.units
        case .specifiers: \.specifiers
        case .headings: \.headings
        case .comments: \.comments
        case .labels: \.labels
        }
    }

    /// The settings label key ("styling.role.<raw>").
    public var labelKey: String { "styling.role.\(rawValue)" }
}

/// r89: the canonical, deterministic opaque sRGB value persisted for a
/// custom syntax color: three strict UInt8 channels, no alpha, no color
/// space tag, no platform color object. Encoding is a stable triple of
/// integers; decoding fails on wrong type, non-finite or out-of-range
/// components so a malformed value can only drop its own slot.
public struct SyntaxSRGBColor: Codable, Equatable, Hashable, Sendable {
    public let r: UInt8
    public let g: UInt8
    public let b: UInt8

    public init(r: UInt8, g: UInt8, b: UInt8) {
        self.r = r
        self.g = g
        self.b = b
    }

    /// Strict finite double components in 0...1; finite in-range values
    /// are clamped and rounded to UInt8, non-finite input yields `nil`
    /// (the caller drops the value for that role only).
    public init?(_ red: Double, _ green: Double, _ blue: Double) {
        guard red.isFinite, green.isFinite, blue.isFinite else { return nil }
        func q(_ v: Double) -> UInt8 {
            UInt8((min(max(v, 0), 1) * 255).rounded())
        }
        self.init(r: q(red), g: q(green), b: q(blue))
    }
}

/// r89: the optional per-role custom color overrides. Every field is
/// independently optional and independently tolerant: a missing whole
/// block decodes to `nil` on the owner, a present block with missing or
/// malformed entries keeps only the valid roles, and unknown keys are
/// ignored. `nil`/absent means "use the preset" for that role.
public struct CustomSyntaxColors: Codable, Equatable, Sendable {
    public var numbers: SyntaxSRGBColor?
    public var operators: SyntaxSRGBColor?
    public var variables: SyntaxSRGBColor?
    public var units: SyntaxSRGBColor?
    public var specifiers: SyntaxSRGBColor?
    public var headings: SyntaxSRGBColor?
    public var comments: SyntaxSRGBColor?
    public var labels: SyntaxSRGBColor?

    public init() {}

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        numbers = (try? c.decodeIfPresent(SyntaxSRGBColor.self, forKey: .numbers))
        operators = (try? c.decodeIfPresent(SyntaxSRGBColor.self, forKey: .operators))
        variables = (try? c.decodeIfPresent(SyntaxSRGBColor.self, forKey: .variables))
        units = (try? c.decodeIfPresent(SyntaxSRGBColor.self, forKey: .units))
        specifiers = (try? c.decodeIfPresent(SyntaxSRGBColor.self, forKey: .specifiers))
        headings = (try? c.decodeIfPresent(SyntaxSRGBColor.self, forKey: .headings))
        comments = (try? c.decodeIfPresent(SyntaxSRGBColor.self, forKey: .comments))
        labels = (try? c.decodeIfPresent(SyntaxSRGBColor.self, forKey: .labels))
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encodeIfPresent(numbers, forKey: .numbers)
        try c.encodeIfPresent(operators, forKey: .operators)
        try c.encodeIfPresent(variables, forKey: .variables)
        try c.encodeIfPresent(units, forKey: .units)
        try c.encodeIfPresent(specifiers, forKey: .specifiers)
        try c.encodeIfPresent(headings, forKey: .headings)
        try c.encodeIfPresent(comments, forKey: .comments)
        try c.encodeIfPresent(labels, forKey: .labels)
    }

    public subscript(role: SyntaxColorRole) -> SyntaxSRGBColor? {
        get { self[keyPath: role.customKeyPath] }
        set { self[keyPath: role.customKeyPath] = newValue }
    }

    public mutating func clear(_ role: SyntaxColorRole) {
        self[role] = nil
    }

    public var isEmpty: Bool {
        Self.allRoles.allSatisfy { self[$0] == nil }
    }

    static let allRoles = SyntaxColorRole.allCases

    private enum CodingKeys: String, CodingKey {
        case numbers, operators, variables, units, specifiers
        case headings, comments, labels
    }
}

/// r90: the ONE sanitizer for persisted installed-font names (family and
/// face). Installed font names come from macOS, so the model treats them
/// as untrusted input: a value is kept only when it is a String that
/// trims to non-empty text, carries no control/newline characters and
/// stays within `maxScalars` Unicode scalars. Everything else — a
/// missing key, a wrong type, an empty or whitespace-only string, a
/// control character, an overlong name — becomes `nil`, so a malformed
/// value can only ever drop its own field.
public enum StylingFontName {
    /// The persisted-name ceiling (Unicode scalars, not bytes).
    public static let maxScalars = 256

    /// The sanitized name, or `nil` when the input is unusable.
    public static func sanitize(_ raw: String?) -> String? {
        guard let raw else { return nil }
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        guard trimmed.unicodeScalars.count <= maxScalars else { return nil }
        guard !trimmed.unicodeScalars.contains(where: {
            CharacterSet.controlCharacters.contains($0)
        }) else {
            return nil
        }
        return trimmed
    }
}

/// r21: the notebook styling section of the settings store.
///
/// Key-by-key optional decode: an old store without the `styling` key,
/// a partial styling payload (one field changed), or a payload with an
/// unknown font/color value each fall back per field to the defaults —
/// never fail, never migrate content (StorePayload.version stays 2).
///
/// Defaults: system proportional regular font; cyan numbers, green
/// variables, purple units, silver `// ` comments; operators,
/// specifiers, heading bodies and prose labels in the base text color.
///
/// Rebrand (December 2026): `syntaxColorSchema` marks which color set the
/// stored role choices use. A store without it predates the rebrand and
/// is translated once by `LegacyRoleColor`; the next save writes the
/// current schema.
///
/// r90 installed fonts: `fontDesign` stays the built-in choice AND the
/// fallback; `fontFamily`/`fontFace` are the optional installed-font
/// selection on top of it (`nil` family = one of the four built-in
/// designs). Both are sanitized independently on decode, and a face can
/// never survive without a family.
public struct StylingPreferences: Codable, Equatable, Sendable {
    public var fontDesign: StylingFontDesign
    /// r90: the selected installed font FAMILY, or `nil` for a built-in
    /// design. The exact macOS family name; unavailable families stay
    /// persisted (so a temporarily missing font can recover) and fall
    /// back to `fontDesign` at resolution time.
    public var fontFamily: String?
    /// r90: the selected installed FACE (PostScript name) within
    /// `fontFamily`, or `nil` for the catalog's deterministic regular
    /// face. Always `nil` when `fontFamily` is `nil`.
    public var fontFace: String?
    public var numbers: RoleColorChoice
    public var operators: RoleColorChoice
    public var variables: RoleColorChoice
    public var units: RoleColorChoice
    public var specifiers: RoleColorChoice
    public var headings: RoleColorChoice
    public var comments: RoleColorChoice
    public var labels: RoleColorChoice
    /// r87: horizontal placement of the answer content in the 200pt
    /// column. Default `.leading` = the pre-r87 layout.
    public var answerColumnAlignment: AnswerColumnAlignment
    /// r87: the answer column surface. Default `.neutral` = the exact
    /// pre-r87 panel background; the other choices are adaptive sRGB
    /// pairs resolved by the app-side palette (the answer glyph color
    /// stays the centrally resolved accessible base for every surface).
    public var answerColumnSurface: AnswerColumnSurface
    /// r89: optional per-role custom syntax colors. `nil` (the default,
    /// and the decoded value for missing/malformed blocks) means every
    /// role renders its preset; a present block overrides only the roles
    /// whose slot holds a value.
    public var customSyntaxColors: CustomSyntaxColors?
    /// The user's answer-column width preference (the adjustable
    /// column), in points. App-global (never per-sheet, never in
    /// `.nlx`); `AnswerColumnGeometry.defaultWidth` (200) is the
    /// factory value. Persisted values are sanitized on decode: a
    /// missing key, a wrong type, a non-finite value or a null all
    /// resolve to the 200 pt default, finite out-of-range values
    /// clamp into `AnswerColumnGeometry.minWidth...maxWidth`.
    public var answerColumnWidth: Double
    /// The color set the role choices are stored in. Always the current
    /// schema in memory: older stores are translated while decoding.
    public private(set) var syntaxColorSchema: Int = StylingPreferences.currentSyntaxColorSchema

    /// The rebrand color set (five swatches). Pre-rebrand stores have no
    /// schema key.
    public static let currentSyntaxColorSchema = 2

    public init(fontDesign: StylingFontDesign = .system,
                fontFamily: String? = nil,
                fontFace: String? = nil,
                numbers: RoleColorChoice = .cyan,
                operators: RoleColorChoice = .standardText,
                variables: RoleColorChoice = .green,
                units: RoleColorChoice = .purple,
                specifiers: RoleColorChoice = .standardText,
                headings: RoleColorChoice = .standardText,
                comments: RoleColorChoice = .silver,
                labels: RoleColorChoice = .standardText,
                answerColumnAlignment: AnswerColumnAlignment = .leading,
                answerColumnSurface: AnswerColumnSurface = .neutral,
                customSyntaxColors: CustomSyntaxColors? = nil,
                answerColumnWidth: Double = AnswerColumnGeometry.defaultWidth) {
        self.fontDesign = fontDesign
        // The initializer applies the same field rules as decoding: both
        // names are sanitized, and a face without a family is dropped.
        let family = StylingFontName.sanitize(fontFamily)
        self.fontFamily = family
        self.fontFace = family == nil ? nil : StylingFontName.sanitize(fontFace)
        self.numbers = numbers
        self.operators = operators
        self.variables = variables
        self.units = units
        self.specifiers = specifiers
        self.headings = headings
        self.comments = comments
        self.labels = labels
        self.answerColumnAlignment = answerColumnAlignment
        self.answerColumnSurface = answerColumnSurface
        self.customSyntaxColors = customSyntaxColors
        self.answerColumnWidth = answerColumnWidth
    }

    public static let defaults = StylingPreferences()

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let d = StylingPreferences.defaults
        // try? decodeIfPresent: a present-but-invalid value (unknown raw
        // string, wrong type) behaves exactly like a missing key and
        // falls back to the field default instead of failing the store.
        fontDesign = (try? c.decodeIfPresent(StylingFontDesign.self, forKey: .fontDesign)) ?? d.fontDesign
        // r90: the two installed-font names decode INDEPENDENTLY and
        // tolerantly (a wrong type drops that field only). A face is
        // meaningless without a family, so an invalid or absent family
        // forces the face to nil as well — otherwise a later family
        // choice could inherit a stale face from a different font.
        let family = StylingFontName.sanitize(
            try? c.decodeIfPresent(String.self, forKey: .fontFamily))
        fontFamily = family
        fontFace = family == nil
            ? nil
            : StylingFontName.sanitize(
                try? c.decodeIfPresent(String.self, forKey: .fontFace))
        // Rebrand: a store without the schema key predates the five-color
        // set and is translated role by role (see `LegacyRoleColor`).
        // A current store decodes directly; an unknown value falls back
        // to the role default, as before.
        let schema = (try? c.decodeIfPresent(Int.self, forKey: .syntaxColorSchema)) ?? nil
        let isLegacy = schema == nil || schema! < Self.currentSyntaxColorSchema
        func role(_ key: CodingKeys, _ r: SyntaxColorRole) -> RoleColorChoice {
            if isLegacy {
                return LegacyRoleColor.migrate(
                    (try? c.decodeIfPresent(String.self, forKey: key)) ?? nil, for: r)
            }
            return (try? c.decodeIfPresent(RoleColorChoice.self, forKey: key))
                ?? d[keyPath: r.presetKeyPath]
        }
        numbers = role(.numbers, .numbers)
        operators = role(.operators, .operators)
        variables = role(.variables, .variables)
        units = role(.units, .units)
        specifiers = role(.specifiers, .specifiers)
        headings = role(.headings, .headings)
        comments = role(.comments, .comments)
        labels = role(.labels, .labels)
        syntaxColorSchema = Self.currentSyntaxColorSchema
        answerColumnAlignment = (try? c.decodeIfPresent(AnswerColumnAlignment.self, forKey: .answerColumnAlignment)) ?? d.answerColumnAlignment
        answerColumnSurface = (try? c.decodeIfPresent(AnswerColumnSurface.self, forKey: .answerColumnSurface)) ?? d.answerColumnSurface
        // r89: the whole custom block is optional and tolerant — a wrong
        // type drops the block (nil), malformed individual entries are
        // already dropped field-by-field inside CustomSyntaxColors.
        customSyntaxColors = try? c.decodeIfPresent(CustomSyntaxColors.self, forKey: .customSyntaxColors)
        // Tolerant, key-by-key like every other field: a missing key (or
        // a present value of the wrong type / null, i.e. a serialized
        // non-finite double) falls back to the 200 pt default; a finite
        // out-of-range value clamps into the hard 140...400 range.
        let rawWidth = try? c.decodeIfPresent(Double.self, forKey: .answerColumnWidth)
        answerColumnWidth = rawWidth == nil
            ? d.answerColumnWidth
            : AnswerColumnGeometry.sanitizePreference(rawWidth!)
    }
}

// MARK: - r90: installed-font typography APIs (pure, model-side)

extension StylingPreferences {
    /// True when an installed font family is selected (so the built-in
    /// `fontDesign` acts only as the fallback for an unavailable font).
    public var hasCustomFont: Bool { fontFamily != nil }

    /// Chooses one of the four BUILT-IN system designs: the design
    /// becomes the selection AND the fallback, and any installed
    /// family/face selection is cleared.
    public mutating func chooseBuiltInDesign(_ design: StylingFontDesign) {
        fontDesign = design
        fontFamily = nil
        fontFace = nil
    }

    /// Chooses an installed font FAMILY (sanitized): the built-in
    /// `fontDesign` is retained as the fallback and the previous face is
    /// cleared (it belonged to another family). An unusable name clears
    /// the family/face selection instead of persisting garbage.
    public mutating func chooseFontFamily(_ family: String?) {
        let sanitized = StylingFontName.sanitize(family)
        fontFamily = sanitized
        fontFace = nil
    }

    /// Chooses the FACE within the currently selected family. The face
    /// is stored only when a valid family exists (and the name is
    /// usable); `nil` restores the catalog's deterministic regular face.
    public mutating func chooseFontFace(_ face: String?) {
        guard fontFamily != nil else {
            fontFace = nil
            return
        }
        fontFace = StylingFontName.sanitize(face)
    }
}

// MARK: - r89: custom syntax color APIs (pure, model-side)

extension StylingPreferences {
    /// The exact preset choice currently set for one role.
    public func presetChoice(for role: SyntaxColorRole) -> RoleColorChoice {
        self[keyPath: role.presetKeyPath]
    }

    /// The custom override for one role, when one exists.
    public func customColor(for role: SyntaxColorRole) -> SyntaxSRGBColor? {
        customSyntaxColors?[role]
    }

    /// Sets (or clears, for `nil`) one role's custom override without
    /// touching its preset or any other field.
    public mutating func setCustomColor(_ color: SyntaxSRGBColor?,
                                        for role: SyntaxColorRole) {
        if let color {
            var table = customSyntaxColors ?? CustomSyntaxColors()
            table[role] = color
            if table.isEmpty { customSyntaxColors = nil }
            else { customSyntaxColors = table }
        } else {
            customSyntaxColors?[role] = nil
            if customSyntaxColors?.isEmpty == true { customSyntaxColors = nil }
        }
    }

    /// Chooses a preset for one role and CLEARS its custom override —
    /// the preset becomes the effective color again.
    public mutating func choosePreset(_ choice: RoleColorChoice,
                                      for role: SyntaxColorRole) {
        self[keyPath: role.presetKeyPath] = choice
        setCustomColor(nil, for: role)
    }

    /// Restores one role to its exact `StylingPreferences.defaults` preset
    /// and clears its custom override.
    public mutating func resetRoleColors(_ role: SyntaxColorRole) {
        let d = Self.defaults
        self[keyPath: role.presetKeyPath] = d[keyPath: role.presetKeyPath]
        setCustomColor(nil, for: role)
    }

    /// Restores the eight role preset fields to `StylingPreferences`
    /// `.defaults` and drops every custom override. Preserves
    /// `fontDesign`, the r90 installed `fontFamily`/`fontFace`
    /// selection, the answer-column settings and every other field —
    /// colors only.
    public mutating func resetAllSyntaxColors() {
        let d = Self.defaults
        for role in SyntaxColorRole.allCases {
            self[keyPath: role.presetKeyPath] = d[keyPath: role.presetKeyPath]
        }
        customSyntaxColors = nil
    }

    /// True when one role differs from the factory defaults (preset or
    /// a custom override is present).
    public func isSyntaxColorNonDefault(_ role: SyntaxColorRole) -> Bool {
        let d = Self.defaults
        return self[keyPath: role.presetKeyPath] != d[keyPath: role.presetKeyPath]
            || customColor(for: role) != nil
    }

    /// Drives the Reset-Syntax-Colors enabled state.
    public var hasNonDefaultSyntaxColors: Bool {
        SyntaxColorRole.allCases.contains { isSyntaxColorNonDefault($0) }
    }
}