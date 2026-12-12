import Foundation
import NumlexCore

// Calculation regressions against INDEPENDENT reference values: every
// expected number here is a physical or arithmetic fact, never a captured
// engine output.

private let calcMarker = String(answerTokenMarker)
private let calcRates = Rates(base: "USD", rates: ["USD": 1, "EUR": 0.5, "RUB": 90])
private let calcNow = Date(timeIntervalSince1970: 1_790_000_000) // 2026-09-21 14:13:20 UTC
private var calcCalendar: Calendar {
    var c = Calendar(identifier: .gregorian)
    c.timeZone = TimeZone(identifier: "UTC")!
    return c
}

private func calcRows(_ content: String, decimalPlaces: Int = 10,
                      context: NumberFormatContext = .legacy) -> [LineResult] {
    let ids = content.components(separatedBy: "\n").map { _ in UUID() }
    let ns = content as NSString
    let refs = (0..<ns.length).filter { ns.character(at: $0) == answerTokenMarkerUTF16 }
        .map { AnswerReference(sourceLineID: ids[0], labelLine: 1, location: $0) }
    return resolveSheet(content: content, lineIDs: ids, references: refs, rates: calcRates,
                        decimalPlaces: decimalPlaces, now: calcNow, calendar: calcCalendar,
                        context: context).lines.map(\.result)
}

private func calcNumber(_ line: String, _ value: Double, _ unit: String? = nil,
                        decimalPlaces: Int = 10, context: NumberFormatContext = .legacy,
                        file: String = #fileID, line at: Int = #line) throws {
    let result = calcRows(line, decimalPlaces: decimalPlaces, context: context).last
    let got: (Double, String?)
    switch result {
    case .number(let v, let u, _, _): got = (v, u)
    case .variable(_, let v, _, _): got = (v, nil)
    case .integer(let v, _): got = (Double(v), nil)
    case .money(let v, let c): got = (v, c)
    default:
        throw CaseFailure(message: "[\(line)] -> \(String(describing: result))", file: file, line: at)
    }
    let tolerance = max(abs(value) * 1e-9, 1e-12)
    guard abs(got.0 - value) <= tolerance, got.1 == unit else {
        throw CaseFailure(message: "[\(line)] expected \(value) \(unit ?? "-"), got \(got.0) \(got.1 ?? "-")",
                          file: file, line: at)
    }
}

private func calcError(_ line: String, file: String = #fileID, line at: Int = #line) throws {
    guard case .error? = calcRows(line).last else {
        throw CaseFailure(message: "[\(line)] must be an error, got "
            + String(describing: calcRows(line).last), file: file, line: at)
    }
}

private func calcShown(_ content: String, places: Int) -> String? {
    calcRows(content, decimalPlaces: places).last.flatMap {
        AnswerDisplay.text(for: $0, decimalPlaces: places)
    }
}

public let calculationCases: [EngineCase] = [
    // MARK: Units

    EngineCase("calc-rates-times-time-in-another-unit") {
        try calcNumber("60 km/h * 30 min", 30, "km")
        try calcNumber("30 min * 60 km/h", 30, "km")
        try calcNumber("30 km/day * 12 h", 15, "km")
        try calcNumber("30 km/day * 2 day", 60, "km")
        try calcNumber("2 m/s * 1 min", 120, "m")
        try calcNumber("100 Mbit/s * 1 h", 360_000, "Mbit")
        try calcNumber("5 kg/m³ * 2 L", 0.01, "kg")
        try calcNumber("2.5 kg/L * 4 L", 10, "kg")
        try calcNumber("60 mph * 15 min", 15, "mi")
    },
    EngineCase("calc-scalar-over-unit") {
        try calcNumber("10 / 2 s", 5, "1/s")
        try calcNumber("1 / 5 m", 0.2, "1/m")
        try calcNumber("100 / 4 kg", 25, "1/kg")
        try calcNumber("1 / 2 s in Hz", 0.5, "Hz")
        try calcNumber("60 / 1 min in Hz", 1, "Hz")
        try calcError("1 / 0 s")
    },
    EngineCase("calc-quotients-cancel-shared-dimensions") {
        try calcNumber("6 m² / 2 m", 3, "m")
        try calcNumber("6 km² / 2 km", 3, "km")
        try calcNumber("6 m³ / 2 m²", 3, "m")
        try calcNumber("12 m³ / 4 m", 3, "m²")
        try calcNumber("6 m² / 2 m + 1 m", 4, "m")
        try calcNumber("1 acre / 1 ft", 43_560, "ft")
        try calcNumber("100 km / 50 km/h", 2, "h")
        try calcNumber("20 kg / 4 kg/m³", 5, "m³")
        try calcNumber("5 GB / 10 MB/s", 500, "s")
        try calcNumber("5 GB / 100 Mbit/s", 400, "s")
        try calcNumber("1 kWh / 2 h", 500, "W")
        try calcNumber("10 m/s / 2 s", 5, "m/s²")
        try calcNumber("10 m / 1 s / 1 s", 10, "m/s²")
        // Genuine rates keep the units they were written in.
        try calcNumber("90 km / 3 day", 30, "km/day")
        try calcNumber("2.5 kg / 5 L", 0.5, "kg/L")
        try calcNumber("5 GB / 100 s", 0.05, "GB/s")
        try calcNumber("6 m / 2 m", 3)
    },
    EngineCase("calc-products-have-real-units") {
        try calcNumber("5 m² * 2 m", 10, "m³")
        try calcNumber("2 ft * 3 ft * 4 ft", 24, "ft³")
        try calcNumber("2 m * 3 m", 6, "m²")
        try calcNumber("1 kW * 1 h", 1, "kWh")
        try calcNumber("10 W * 3 h", 30, "Wh")
        try calcNumber("10 W * 3 h in kWh", 0.03, "kWh")
        try calcNumber("100 W * 60 s", 6_000, "J")
        try calcNumber("5 N * 2 m", 10, "J")
        try calcNumber("2 kg * (3 m/s)^2", 18, "J")
        try calcNumber("12 V * 2 A", 24, "W")
    },
    EngineCase("calc-acceleration-has-its-own-dimension") {
        try calcNumber("10 m/s² * 2 s", 20, "m/s")
        try calcNumber("2 kg * 10 m/s²", 20, "N")
        try calcNumber("2 kg * 10 m/s² in N", 20, "N")
        try calcNumber("20 N / 2 kg", 10, "m/s²")
        try calcNumber("10 m/s² in ft/s²", 32.808398950131235, "ft/s²")
        try calcNumber("1 g0 to m/s²", 9.80665, "m/s²")
        try calcError("10 m²/s² in m/s²")
        try calcError("10 m/s in m/s²")
    },
    EngineCase("calc-density-has-its-own-dimension") {
        try calcNumber("1000 kg/m³ to g/L", 1000, "g/L")
        try calcNumber("1 g/cm³ to kg/m³", 1000, "kg/m³")
        try calcNumber("10 kg / 2 m³ in g/L", 5, "g/L")
        try calcNumber("2 m³ * 3 kg/m³", 6, "kg")
    },
    EngineCase("calc-catalog-constants") {
        for (line, value, unit) in [
            ("1 TiB to GiB", 1024.0, "GiB"), ("1 tebibyte to bytes", 1_099_511_627_776, "B"),
            ("1 PiB to TiB", 1024, "TiB"), ("1 pebibyte to tebibytes", 1024, "TiB"),
            ("1 TiB to Tib", 8, "Tib"), ("1 TB to TiB", 0.9094947017729282, "TiB"),
            ("1 rem to Sv", 0.01, "Sv"), ("1 Sv to rem", 100, "rem"),
            ("100 rem to mSv", 1000, "mSv"),
            ("1 light-year to km", 9_460_730_472_580.8, "km"),
            ("1 kilowatt-hour to J", 3_600_000, "J"), ("1 watt-hour to J", 3600, "J"),
            ("1 pound-force to N", 4.4482216152605, "N"), ("1 lb-ft to N·m", 1.3558179483314004, "N·m"),
            ("1 kilogram-force to N", 9.80665, "N"), ("1 foot-candle to lx", 10.76391041670972, "lx"),
            ("1 g-force to m/s²", 9.80665, "m/s²"), ("1 eV to J", 1.602176634e-19, "J"),
        ] {
            try calcNumber(line, value, unit)
        }
    },
    EngineCase("calc-percent-of-a-quantity") {
        try calcNumber("200 km + 10%", 220, "km")
        try calcNumber("200 km - 10%", 180, "km")
        try calcNumber("100 m + 5% + 5%", 110.25, "m")
        try calcNumber("5 km + 10% - 2 km", 3.5, "km")
        try calcNumber("x = 200 km\nx + 10%", 220, "km")
        try calcNumber("200 km\n\(calcMarker) + 10%", 220, "km")
        try calcNumber("(100 + 10%) * 2 km", 220, "km")
        try calcNumber("5 km + 10 %", 5.5, "km")
        try calcNumber("5 km * 10%", 0.5, "km")
        try calcNumber("20% of 5 km", 1, "km")
        try calcNumber("20% of 5 km + 1 km", 2, "km")
        try calcNumber("300 + 20 km", 320, "km")
        // A duration grows by its own share.
        guard case .number(let v, let u, _, _)? = calcRows("2 h + 50%").last else {
            throw CaseFailure(message: "2 h + 50%")
        }
        try expectClose(v * (u == "min" ? 60 : 3600), 10_800, 1e-6, "2 h + 50% is three hours")
    },
    EngineCase("calc-a-unitless-quotient-is-an-ordinary-number") {
        try calcNumber("5 m / 3 m", 5.0 / 3)
        try calcNumber("5 m / 5 m + 1", 2)
        try calcNumber("5 m / 2 m\n1\ntotal", 3.5)
        try calcNumber("x = 6 m / 2 m\nx + 1", 4)
        try calcNumber("5 m / 2 m\n\(calcMarker) + 1", 3.5)
        try expectEqual(calcShown("6 m / 2 m", places: 2), "3", "no dangling space")
    },

    // MARK: Precision

    EngineCase("calc-display-places-never-change-the-calculation") {
        for content in ["10/3\n\(calcMarker) * 3", "x = 10/3\nx * 3", "x = 1/3\ny = x * 3\ny * 10",
                        "0.004\n\(calcMarker) * 2500", "y = 0.004\ny * 2500"] {
            for places in [2, 7, 10] { try calcNumber(content, 10, decimalPlaces: places) }
        }
        try calcNumber("x = 2/3\nx * 1000", 2000.0 / 3, decimalPlaces: 2)
        try calcNumber("1/3\n1/3\n1/3\ntotal", 1, decimalPlaces: 2)
        try calcNumber("1/3\n1/3\n1/3\nsubtotal", 1, decimalPlaces: 2)
        try calcNumber("0.00000001\n\(calcMarker) * 100000000", 1, decimalPlaces: 2)
        // What is SHOWN still follows the setting.
        try expectEqual(calcShown("10/3", places: 2), "3.33")
        try expectEqual(calcShown("10/3\n\(calcMarker) * 3", places: 2), "10")
        try expectEqual(calcShown("10/3\n\(calcMarker) * 3", places: 10), "10")
        try expectEqual(calcShown("x = 1/3\nx * 3", places: 10), "1")
        try expectEqual(calcShown("2/3", places: 7), "0.6666667")
    },
    EngineCase("calc-binary-noise-stays-hidden") {
        for (line, want) in [("0.1 + 0.2", "0.3"), ("1.1 * 1.1", "1.21"), ("4.35 * 100", "435"),
                             ("0.1 + 0.7", "0.8"), ("3 * 1.1", "3.3"), ("1.15 + 2.30", "3.45")] {
            try expectEqual(calcShown(line, places: 10), want, line)
        }
        try expectEqual(calcRows("0.1 + 0.2").last, .number(value: 0.3, unit: nil), "a clean value")
        for line in ["0.1 + 0.2 == 0.3", "0.1 + 0.2 <= 0.3", "0.1 + 0.2 >= 0.3", "1.1 * 1.1 == 1.21"] {
            try expectEqual(calcRows(line).last, .boolean(value: true), line)
        }
        for line in ["0.1 + 0.2 < 0.3", "0.1 + 0.2 != 0.3", "1 == 1.0000001", "2 < 1"] {
            try expectEqual(calcRows(line).last, .boolean(value: false), line)
        }
        // Extreme magnitudes are untouched.
        try calcNumber("10^300 * 2", 2e300)
        try calcNumber("1 / 10^12", 1e-12)
    },

    // MARK: Numbers as typed

    EngineCase("calc-scientific-notation") {
        for (line, value) in [("1e3", 1000.0), ("1e+3", 1000), ("2E10", 2e10), ("1.5e-3", 0.0015),
                              ("1e3 + 1", 1001), ("5 * 1e-2", 0.05), ("-1e3", -1000),
                              ("6.02e23", 6.02e23), ("1e+19", 1e19), ("max(1e3, 5)", 1000),
                              ("10% of 1e3", 100), ("x = 1e3\nx + 1", 1001),
                              ("5\n\(calcMarker) + 1e3", 1005), ("median of 1e3, 5, 7", 7)] {
            try calcNumber(line, value)
        }
        try calcNumber("1e3 km", 1000, "km")
        try calcNumber("1e3 km to m", 1_000_000, "m")
        try expectEqual(calcRows("1e3 > 999").last, .boolean(value: true))
        // The answer the app shows is the number it reads back.
        try expectEqual(calcRows("10^19").last, calcRows(calcShown("10^19", places: 10) ?? "").last)
        // Not an exponent: an identifier, a missing exponent, an overflow.
        try calcError("1e400")
        try calcNumber("e2 = 5\ne2 + 1", 6)
        for context in [NumberFormatContext.resolve(RegionalNumberPreferences(
            region: .westernEurope, convertForeignOnPaste: false, showThousandsSeparator: true,
            useCompactNotation: false))] {
            try calcNumber("1,5e3", 1500, context: context)
        }
    },
    EngineCase("calc-mathematical-words-are-never-dropped") {
        // Neutral prose around one number still reads as that number…
        try calcNumber("5 apples + 3 apples", 8)
        try calcNumber("room 101", 101)
        try calcNumber("max 5 people", 5)
        // …but a word that changes the value is not neutral.
        for line in ["sin 30", "ln 10", "1 million", "2 thousand", "3 dozen", "5 billion + 1",
                     "3 hundred", "2 pi", "2pi", "tau 2", "3pm in Tokyo", "9 am in London", "1e400 + 1"] {
            try calcError(line)
        }
        try calcNumber("sqrt(16)", 4)
        try calcNumber("sqrt 16", 4)
        try calcNumber("5M + 1", 5_000_001)
    },
    EngineCase("calc-percent-phrases-over-named-values") {
        try calcNumber("rent = 200\n10% of rent", 20)
        try calcNumber("rent = 200\n10% off rent", 180)
        try calcNumber("rent = 200\n10% on rent", 220)
        try calcNumber("rent = 200\n50 as % of rent", 0.25)
        try calcNumber("rent = 200\n50 is what % of rent", 0.25)
        try calcNumber("monthly rent = 200\n10% of monthly rent", 20)
        try calcNumber("monthly rent = 200\n15% off monthly rent", 170)
        try calcNumber("rent = $200\n10% of rent", 20, "USD")
        try calcNumber("monthly rent = $200\n10% off monthly rent", 180, "USD")
        try calcNumber("x = 200\n10% off x", 180)
        try calcNumber("rate = 10%\nrate of 200", 20)
        try calcNumber("a = 50\nb = 200\na as % of b", 0.25)
        try calcError("10% of nothing")
    },
    EngineCase("calc-regional-grouping-reads-back") {
        for id in ["de_CH", "en_US", "de_DE", "ru_RU", "fr_FR", "ar_EG", "ar_AE", "fa_IR", "ba_RU",
                   "pl_PL", "pt_BR", "en_IN", "es_ES", "sv_SE", "ja_JP", "he_IL", "hi_IN"] {
            let context = NumberFormatContext.resolve(RegionalNumberPreferences.newDefaults,
                                                      locale: Locale(identifier: id))
            for value in [1234.5, 1_234_567, 0.25] {
                let text = formatDisplayValue(value, decimalPlaces: 7, context: context)
                try calcNumber(text, value, context: context)
                try calcNumber(text + " + 1", value + 1, context: context)
                try calcNumber(text + " km", value, "km", context: context)
                try calcNumber(text + " km to m", value * 1000, "m", context: context)
                try calcNumber("5\n\(calcMarker) + " + text, value + 5, context: context)
            }
            let typed = InputFormatting.formatDocument("1234567 + 1", prefs: .defaults, context: context).text
            try calcNumber(typed, 1_234_568, context: context)
        }
        let swiss = NumberFormatContext.resolve(RegionalNumberPreferences.newDefaults,
                                                locale: Locale(identifier: "de_CH"))
        try calcNumber("1'234.5", 1234.5, context: swiss)
        try calcNumber("1’234.5 + 1", 1235.5, context: swiss)
        try calcNumber("$1’234.50", 1234.5, "USD", context: swiss)
    },

    // MARK: Time zones

    EngineCase("calc-time-zones-by-everyday-names") {
        // 14:13 UTC.
        for (line, hour, minute) in [("time in New York", 10, 13), ("time in New York City", 10, 13),
                                     ("time in Los Angeles", 7, 13), ("time in UTC+5:30", 19, 43),
                                     ("time in UTC-3:30", 10, 43), ("time in GMT+5:30", 19, 43),
                                     ("time in UTC+5", 19, 13), ("time in UTC-5", 9, 13),
                                     ("time in UTC", 14, 13), ("time in ACST", 23, 43),
                                     ("9am New York in London", 14, 0), ("3pm UTC+5:30 in UTC", 9, 30)] {
            guard case .clock(let h, let m, _, _, _)? = calcRows(line).last else {
                throw CaseFailure(message: "[\(line)] -> \(String(describing: calcRows(line).last))")
            }
            try expectEqual([h, m], [hour, minute], line)
        }
        for line in ["time in UTC+25", "time in UTC+5:75", "time in UTC+", "time in Nowhereville"] {
            try calcError(line)
        }
    },

    // MARK: One context everywhere

    EngineCase("calc-previous-answer-uses-the-sheet-contexts") {
        let west = NumberFormatContext.resolve(RegionalNumberPreferences(
            region: .westernEurope, convertForeignOnPaste: false, showThousandsSeparator: true,
            useCompactNotation: false))
        for (line, context) in [("max(1,5; 2)", west), ("1.234,5 + 1", west), ("1 + 1", .legacy)] {
            let content = line + "\n"
            let plan = PreviousAnswerPlan.plan(content: content, lineIDs: [UUID(), UUID()],
                                               caret: (content as NSString).length, op: "+",
                                               rates: calcRates, context: context)
            try expectEqual(plan?.sourceLineIndex, 0, line)
        }
        let units = UnitResolver.resolve([UserUnitDefinition(name: "block", definition: "660 ft")],
                                         constants: []).context
        let content = "2 block\n"
        let plan = PreviousAnswerPlan.plan(content: content, lineIDs: [UUID(), UUID()], caret: 8, op: "+",
                                           rates: calcRates, unitContext: units)
        try expectEqual(plan?.sourceLineIndex, 0, "a custom-unit answer qualifies")
        // Every evaluation in the app model shares one context set.
        let path = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().appendingPathComponent("Sources/NumlexApp/AppModel.swift")
        let model = try String(contentsOf: path, encoding: .utf8)
        let calls = model.components(separatedBy: "resolveSheet(content:").dropFirst()
        try expectEqual(calls.count, 5, "every resolve in the model is checked")
        for call in calls {
            try expect(call.prefix(900).contains("localUnits: localUnitContext"),
                       "a resolve without the local-unit context")
        }
        guard let plan = model.range(of: "PreviousAnswerPlan.plan(") else {
            throw CaseFailure(message: "previous-answer call")
        }
        let arguments = model[plan.upperBound...].prefix(700)
        for name in ["context: numberContext", "unitContext: unitContext", "localUnits: localUnitContext",
                     "preferences: settings.temporal", "financial: financialContext"] {
            try expect(arguments.contains(name), "previous answer evaluates with \(name)")
        }
    },
]
