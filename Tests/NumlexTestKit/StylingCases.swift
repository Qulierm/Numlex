import Foundation
import NumlexCore

// MARK: - r21: StylingPreferences store behavior
//
// Old/partial/full decode, defaults equality, round-trip and fallback
// for unknown font/color raw values. The store version is NOT bumped by
// the styling key: decoding is purely additive, so pre-r21 stores keep
// loading with styling defaults.

public let stylingCases: [EngineCase] = [
    EngineCase("styling-old-store-decodes-to-defaults") {
        // Exactly the pre-r21 payload shape: no `styling` key at all.
        let old = """
        {"decimalPlaces": 10, "fontSizeKey": "tf", "language": "en",
         "sheetName": "Sheet", "lineNumbers": true, "fontColor": "white",
         "input": {"padOperators": true, "replaceAsterisk": true,
                   "replaceBacktick": false, "quickOperators": true,
                   "groupNumbers": true, "insertPreviousAnswer": true}}
        """
        let s = try JSONDecoder().decode(AppSettings.self, from: Data(old.utf8))
        try expectEqual(s.styling, StylingPreferences.defaults, "old store gets styling defaults")
        try expectEqual(AppSettings.defaults.styling, StylingPreferences.defaults,
                        "defaults object equality")
    },
    EngineCase("styling-partial-payload-defaults-key-by-key") {
        // One field present, the rest must come from the defaults.
        let partial = """
        {"decimalPlaces": 10, "fontSizeKey": "tf", "language": "en",
         "sheetName": "Sheet", "lineNumbers": true, "fontColor": "white",
         "styling": {"fontDesign": "rounded"}}
        """
        let s = try JSONDecoder().decode(AppSettings.self, from: Data(partial.utf8))
        try expectEqual(s.styling.fontDesign, .rounded, "present field decodes")
        try expectEqual(s.styling.numbers, .cyan, "absent role falls back")
        try expectEqual(s.styling.operators, .standardText, "absent role falls back")
        try expectEqual(s.styling.variables, .green, "absent role falls back")
        try expectEqual(s.styling.units, .purple, "absent role falls back")
        try expectEqual(s.styling.specifiers, .standardText, "absent role falls back")
        try expectEqual(s.styling.headings, .standardText, "absent role falls back")
        try expectEqual(s.styling.comments, .silver, "absent role falls back")
        try expectEqual(s.styling.labels, .standardText, "absent role falls back")
    },
    EngineCase("styling-unknown-raw-values-fallback") {
        // Unknown font/color strings must never fail the whole store:
        // they fall back per field to the defaults.
        let weird = """
        {"decimalPlaces": 10, "fontSizeKey": "tf", "language": "en",
         "sheetName": "Sheet", "lineNumbers": true, "fontColor": "white",
         "styling": {"fontDesign": "comic-sans", "numbers": "neon",
                     "comments": "rainbow", "variables": "green"}}
        """
        let s = try JSONDecoder().decode(AppSettings.self, from: Data(weird.utf8))
        try expectEqual(s.styling.fontDesign, .system, "unknown font falls back")
        try expectEqual(s.styling.numbers, .cyan, "unknown color falls back")
        try expectEqual(s.styling.comments, .silver, "unknown color falls back")
        try expectEqual(s.styling.variables, .green, "known color survives")
    },
    EngineCase("styling-roundtrip") {
        var s = AppSettings.defaults
        s.styling = StylingPreferences(fontDesign: .monospaced,
                                       numbers: .silver,
                                       operators: .cyan,
                                       variables: .standardText,
                                       units: .green,
                                       specifiers: .purple,
                                       headings: .silver,
                                       comments: .standardText,
                                       labels: .purple)
        let data = try JSONEncoder().encode(s)
        let back = try JSONDecoder().decode(AppSettings.self, from: data)
        try expectEqual(back, s, "encode/decode round-trip is exact")
        try expectEqual(back.styling, s.styling, "styling survives round-trip")
    },
    EngineCase("styling-font-choices-are-finite-and-stable") {
        let raw = StylingFontDesign.allCases.map(\.rawValue)
        try expectEqual(raw, ["system", "rounded", "serif", "monospaced"],
                        "font design set is the finite native list")
        for design in StylingFontDesign.allCases {
            let data = try JSONEncoder().encode(design)
            let back = try JSONDecoder().decode(StylingFontDesign.self, from: data)
            try expectEqual(back, design, "design \(design.rawValue) round-trips")
        }
    },
    EngineCase("styling-color-choices-are-finite-and-stable") {
        let raw = RoleColorChoice.allCases.map(\.rawValue)
        try expectEqual(raw, ["standardText", "cyan", "green", "purple", "silver"],
                        "color set is the finite swatch list")
        for color in RoleColorChoice.allCases {
            let data = try JSONEncoder().encode(color)
            let back = try JSONDecoder().decode(RoleColorChoice.self, from: data)
            try expectEqual(back, color, "color \(color.rawValue) round-trips")
        }
    },
    EngineCase("styling-defaults-match-current-app") {
        let d = StylingPreferences.defaults
        // Rebrand defaults: proportional system font, cyan numbers,
        // green variables, purple units, silver `// ` comments; the
        // rest keep the base text color.
        try expectEqual(d.fontDesign, .system)
        try expectEqual(d.numbers, .cyan)
        try expectEqual(d.operators, .standardText)
        try expectEqual(d.variables, .green)
        try expectEqual(d.units, .purple)
        try expectEqual(d.specifiers, .standardText)
        try expectEqual(d.headings, .standardText)
        try expectEqual(d.comments, .silver)
        try expectEqual(d.labels, .standardText)
    },

    // MARK: Rebrand (December 2026): pre-rebrand role colors

    EngineCase("styling-rebrand-untouched-old-defaults-get-new-defaults") {
        // A pre-rebrand store writes every role explicitly, so an
        // untouched profile still says comments = "blue". It must get the
        // new default (silver), not the blue → cyan successor.
        let old = """
        {"fontDesign": "system", "numbers": "cyan", "operators": "standardText",
         "variables": "green", "units": "pinkPurple", "specifiers": "standardText",
         "headings": "standardText", "comments": "blue", "labels": "standardText"}
        """
        let s = try JSONDecoder().decode(StylingPreferences.self, from: Data(old.utf8))
        try expectEqual(s, StylingPreferences.defaults, "an untouched profile is the new default")
        try expectEqual(s.comments, .silver, "comments become silver, not cyan")
        try expectEqual(s.units, .purple, "units become purple")
        try expect(!s.hasNonDefaultSyntaxColors, "nothing counts as changed")
    },
    EngineCase("styling-rebrand-user-choices-map-to-successors") {
        let old = """
        {"numbers": "pinkPurple", "operators": "blue", "variables": "cyan",
         "units": "moneyPurple", "specifiers": "green", "headings": "blue",
         "comments": "green", "labels": "moneyPurple"}
        """
        let s = try JSONDecoder().decode(StylingPreferences.self, from: Data(old.utf8))
        try expectEqual(s.numbers, .purple, "pink-purple → purple")
        try expectEqual(s.operators, .cyan, "blue → cyan")
        try expectEqual(s.variables, .cyan, "cyan stays cyan")
        try expectEqual(s.units, .purple, "money purple → purple")
        try expectEqual(s.specifiers, .green, "green stays green")
        try expectEqual(s.headings, .cyan, "blue → cyan")
        try expectEqual(s.comments, .green, "a changed comments role keeps its choice")
        try expectEqual(s.labels, .purple, "money purple → purple")
    },
    EngineCase("styling-rebrand-keeps-custom-colors") {
        let old = """
        {"comments": "blue", "numbers": "blue",
         "customSyntaxColors": {"comments": {"r": 10, "g": 20, "b": 30},
                                "units": {"r": 1, "g": 2, "b": 3}}}
        """
        let s = try JSONDecoder().decode(StylingPreferences.self, from: Data(old.utf8))
        try expectEqual(s.customColor(for: .comments), SyntaxSRGBColor(r: 10, g: 20, b: 30),
                        "a custom comments color is kept")
        try expectEqual(s.customColor(for: .units), SyntaxSRGBColor(r: 1, g: 2, b: 3),
                        "a custom units color is kept")
        try expectEqual(s.comments, .silver, "the preset under a custom color still migrates")
        try expectEqual(s.numbers, .cyan, "a chosen blue becomes cyan")
    },
    EngineCase("styling-rebrand-migrates-once") {
        // After migration the store is written with the current schema,
        // and decoding it again changes nothing: a role the user then
        // sets to cyan is not mistaken for an old default.
        let old = #"{"comments": "blue", "headings": "blue"}"#
        var s = try JSONDecoder().decode(StylingPreferences.self, from: Data(old.utf8))
        try expectEqual(s.syntaxColorSchema, StylingPreferences.currentSyntaxColorSchema)
        s.choosePreset(.cyan, for: .comments)
        let data = try JSONEncoder().encode(s)
        let json = try JSONSerialization.jsonObject(with: data) as! [String: Any]
        try expectEqual(json["syntaxColorSchema"] as? Int, 2, "the schema is written")
        let back = try JSONDecoder().decode(StylingPreferences.self, from: data)
        try expectEqual(back, s, "a current store round-trips exactly")
        try expectEqual(back.comments, .cyan, "a current choice is not migrated again")
        try expectEqual(back.headings, .cyan, "the migrated value stays")
    },
    EngineCase("styling-rebrand-current-schema-rejects-old-raw-values") {
        // In a current store an old raw value is simply unknown and falls
        // back to the role default, like any other unknown value.
        let current = #"{"syntaxColorSchema": 2, "comments": "blue", "units": "pinkPurple", "numbers": "silver"}"#
        let s = try JSONDecoder().decode(StylingPreferences.self, from: Data(current.utf8))
        try expectEqual(s.comments, .silver)
        try expectEqual(s.units, .purple)
        try expectEqual(s.numbers, .silver, "a current value decodes directly")
    },
    EngineCase("styling-rebrand-full-settings-store-migrates") {
        let old = """
        {"decimalPlaces": 10, "fontSizeKey": "tf", "language": "en",
         "sheetName": "Sheet", "lineNumbers": true, "fontColor": "white",
         "styling": {"numbers": "cyan", "units": "pinkPurple", "comments": "blue",
                     "headings": "moneyPurple"}}
        """
        let s = try JSONDecoder().decode(AppSettings.self, from: Data(old.utf8))
        try expectEqual(s.styling.comments, .silver)
        try expectEqual(s.styling.units, .purple)
        try expectEqual(s.styling.headings, .purple)
        try expectEqual(s.styling.numbers, .cyan)
    },
]