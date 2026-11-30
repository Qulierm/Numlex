import Foundation
import NumlexCore

// Crash-safety regressions. A Swift trap takes the whole app down, and the
// text that caused it is already saved, so the app would crash again on
// every launch. Any input must therefore produce a result or an error.

private let csMarker = String(answerTokenMarker)
private let csRates = Rates(base: "USD", rates: ["USD": 1, "EUR": 0.5, "JPY": 150, "KWD": 0.3])
private let csNow = Date(timeIntervalSince1970: 1_790_000_000)
private var csCalendar: Calendar {
    var c = Calendar(identifier: .gregorian)
    c.timeZone = TimeZone(identifier: "UTC")!
    return c
}
private let csWest = NumberFormatContext.resolve(
    RegionalNumberPreferences(region: .westernEurope, convertForeignOnPaste: true,
                              showThousandsSeparator: true, useCompactNotation: true))

/// Evaluates with every marker linked to line 1.
private func csRows(_ content: String, context: NumberFormatContext = .legacy) -> [SheetLine] {
    let ids = content.components(separatedBy: "\n").map { _ in UUID() }
    let ns = content as NSString
    let refs = (0..<ns.length).filter { ns.character(at: $0) == answerTokenMarkerUTF16 }
        .map { AnswerReference(sourceLineID: ids[0], labelLine: 1, location: $0) }
    return resolveSheet(content: content, lineIDs: ids, references: refs, rates: csRates,
                        decimalPlaces: 10, now: csNow, calendar: csCalendar, context: context).lines
}

/// Evaluates, formats and renders in every notation.
private func csExercise(_ content: String, context: NumberFormatContext = .legacy) {
    let rows = csRows(content, context: context)
    for row in rows {
        for notation in NumberNotation.allCases {
            for style in NegativeStyle.allCases {
                for pattern in ["#,##0.00", "0%", "0.###E+0"] {
                    var prefs = NumberPresentationPreferences.defaults
                    prefs.notation = notation
                    prefs.negativeStyle = style
                    prefs.customPattern = pattern
                    prefs.fractionPreset = .e1000
                    _ = AnswerDisplay.text(for: row.result, decimalPlaces: 10, context: context,
                                           notation: notation, prefs: prefs)
                    _ = AnswerDisplay.displayText(for: row.result, decimalPlaces: 2, context: context,
                                                  notation: notation, prefs: prefs)
                }
            }
        }
    }
    _ = SheetFooterStatistics.compute(rows, statistic: .sum)
    _ = InputFormatting.formatDocument(content, prefs: .defaults, rates: csRates, context: context)
    _ = SyntaxClassifier.spans(for: content, rates: csRates, decimalPlaces: 10, context: context,
                               now: csNow, calendar: csCalendar)
    _ = Sheet.autoTitle(from: content, fallback: "x")
}

private let csExtremes = [
    "9223372036854775807", "9223372036854775808", "-9223372036854775808", "-9223372036854775809",
    "18446744073709551616", "10^19", "10^300", "2^63", "-2^63", "1000000000000000000000000000000",
    "0x7FFFFFFFFFFFFFFF", "0", "0.0000000000000001",
]

private let csTemplates = [
    "{}", "{} as fraction", "{} as hex", "{} in octal", "bin({})", "{} as percent", "{}%", "{}x",
    "{} + 1", "{} & 1", "{} | 1", "{} xor 3", "1 << {}", "{} >> 1", "0x7FFFFFFFFFFFFFFF * {}",
    "0x1 + {}", "{} mod 7", "{}/3 as fraction", "{}/3 of 600", "{} hours as laptime",
    "{} s as elapsed", "1:00:00 + {} hours", "10:30 + {} hours", "10:30 - {} min", "10:30 + {} days",
    "now + {} hours", "now - {} s", "{} hours as timespan", "{} to date", "today + {} days",
    "today + {} workdays", "today - {} workdays", "{} frames / 24 fps", "00:00:10:00 @ 24 fps + {} frames",
    "{}:00:00:00 @ 24 fps", "${}", "${} after 3 years at 7%", "{} km to m", "{} C to F",
    "{}° as DMS", "{}° N, 0° E", "random number between 0 and {}", "rand(0, {})",
    "{}\n\(csMarker) & 1", "{}\n\(csMarker) as hex", "{}\nbin(\(csMarker))", "{}\n\(csMarker) as fraction",
    "{}\n\(csMarker) + 1", "{}\ntoday + \(csMarker) days", "x = {}\nx as fraction", "{}\n{}\ntotal last {}",
    "time in UTC+{}",
]

public let crashSafetyCases: [EngineCase] = [
    EngineCase("crash-safety-extreme-values-never-trap") {
        for template in csTemplates {
            for value in csExtremes {
                csExercise(template.replacingOccurrences(of: "{}", with: value))
            }
        }
    },
    EngineCase("crash-safety-extreme-values-never-trap-in-comma-locales") {
        for template in csTemplates {
            for value in ["9223372036854775808", "-9223372036854775808", "10^19"] {
                csExercise(template.replacingOccurrences(of: "{}", with: value), context: csWest)
            }
        }
    },

    // MARK: Exact integers at the edge of Int64

    EngineCase("crash-safety-integer-literals-stop-at-int64") {
        try expectEqual(IntLiteral.decode("9223372036854775807")?.value, Int64.max, "the largest")
        for text in ["9223372036854775808", "9223372036854775809", "18446744073709551616",
                     "0x8000000000000000", "0xFFFFFFFFFFFFFFFF", "0o1000000000000000000000"] {
            try expect(IntLiteral.decode(text) == nil, "\(text) is outside Int64")
        }
        try expectEqual(IntLiteral.decode("0x7FFFFFFFFFFFFFFF")?.value, Int64.max, "largest hex")
        try expectEqual(IntLiteral.decode("0o777777777777777777777")?.value, Int64.max, "largest octal")
    },
    EngineCase("crash-safety-int64-min-renders-in-every-notation") {
        let context = NumberFormatContext.legacy
        func text(_ n: NumberNotation, _ style: NegativeStyle = .minus) -> String {
            var p = NumberPresentationPreferences.defaults
            p.negativeStyle = style
            p.customPattern = "0"
            return NumberPresentation.formatInt64(Int64.min, notation: n, precision: 2, prefs: p,
                                                  context: context)
        }
        try expectEqual(text(.decimal), "-9,223,372,036,854,775,808")
        try expectEqual(text(.decimal, .parentheses), "(9,223,372,036,854,775,808)")
        try expectEqual(text(.automatic), "-9,223,372,036,854,775,808")
        try expectEqual(text(.fraction), "-9223372036854775808")
        try expectEqual(text(.scientific), "-9.22e+18")
        try expectEqual(text(.custom), "-9223372036854775808")
        try expectEqual(IntLiteral.format(Int64.min, radix: 16), "-0x8000000000000000", "prefix kept")
        try expectEqual(IntLiteral.format(-255, radix: 16), "-0xFF")
        try expectEqual(text(.decimal), NumberPresentation.formatInt64(
            Int64.min, notation: .decimal, precision: 2, prefs: .defaults, context: context))
        // A percent pattern scales past Int64 without wrapping.
        var percent = NumberPresentationPreferences.defaults
        percent.customPattern = "0%"
        try expectEqual(NumberPresentation.formatInt64(Int64.max, notation: .custom, precision: 2,
                                                       prefs: percent, context: context),
                        "922337203685477580700%")
    },
    EngineCase("crash-safety-ordinary-numbers-are-unchanged") {
        // The guards only act outside the representable range.
        func shown(_ line: String, _ notation: NumberNotation) -> String? {
            csRows(line).last.flatMap {
                AnswerDisplay.text(for: $0.result, decimalPlaces: 4, context: .legacy, notation: notation)
            }
        }
        try expectEqual(shown("1.75", .fraction), "1 3/4")
        try expectEqual(shown("-0.5", .fraction), "-1/2")
        try expectEqual(shown("12", .fraction), "12")
        try expectEqual(shown("0.75 as fraction", .automatic), "3/4")
        try expectEqual(shown("-1.5 as fraction", .automatic), "-3/2")
        try expectEqual(shown("255 as hex", .automatic), "0xFF")
        try expectEqual(shown("10^19", .fraction), shown("10^19", .decimal), "no exact fraction: decimal")
        if case .error? = csRows("10^19 as fraction").last?.result {} else {
            try expect(shown("10^19 as fraction", .automatic) != nil, "a value or an error, never a trap")
        }
    },

    // MARK: Time

    EngineCase("crash-safety-unrepresentable-clock-offsets-are-errors") {
        for line in ["10:30 + 999999999999999999999999 seconds", "10:30 + 99999999999999 hours",
                     "now + 99999999999999 hours", "now - 999999999999999999 days"] {
            guard case .error? = csRows(line).last?.result else {
                throw CaseFailure(message: "\(line) -> \(String(describing: csRows(line).last?.result))")
            }
        }
        // Ordinary offsets still work.
        try expectEqual(csRows("10:30 + 48 hours").last?.result,
                        .clock(hour: 10, minute: 30, second: 0, hasSeconds: false, dayOffset: 2))
        try expectEqual(csRows("23:00 + 2 hours").last?.result,
                        .clock(hour: 1, minute: 0, second: 0, hasSeconds: false, dayOffset: 1))
    },
    EngineCase("crash-safety-laptime-text-carries-and-never-traps") {
        for (seconds, want) in [(0.0, "00:00:00"), (90, "00:01:30"), (59.999, "00:01:00"),
                                (3599.999, "01:00:00"), (1.5, "00:00:01.50"), (-61, "-00:01:01"),
                                (59.99, "00:00:59.99"), (360_000, "100:00:00")] {
            try expectEqual(AnswerDisplay.laptimeText(seconds), want, "laptime \(seconds)")
        }
        for seconds in [1e18, 3.6e23, 1e300, Double.greatestFiniteMagnitude, -1e300,
                        Double.infinity, -Double.infinity, Double.nan] {
            try expect(!AnswerDisplay.laptimeText(seconds).isEmpty, "laptime \(seconds)")
        }
    },
    EngineCase("crash-safety-custom-timezone-offsets") {
        for id in ["GMT+99999999999999999", "UTC-9223372036854775807", "UTC+9223372036854775807:59",
                   "GMT+5:9223372036854775807", "UTC+", "UTC--5", "GMT+25"] {
            var prefs = TemporalPreferences.defaults
            prefs.customTimeZones = [CustomTimeZone(name: "Zed", identifier: id)]
            _ = resolveSheet(content: "time in Zed\n3pm Zed in Tokyo", lineIDs: [UUID(), UUID()],
                             references: [], rates: csRates, decimalPlaces: 10, now: csNow,
                             calendar: csCalendar, preferences: prefs)
        }
    },

    EngineCase("crash-safety-every-typed-prefix-is-safe") {
        // A line passes through every one of its prefixes while it is
        // being typed; `time in GMT+` alone indexed an empty field list.
        for line in ["time in GMT+5:30", "3pm GMT-3 in Tokyo", "0x7F << 4", "45° 30′ 15″ N, 12° E",
                     "distance between 1° N, 2° E and Tokyo", "00:00:10:00 @ 24 fps + 5 frames",
                     "2019-04-01T15:30:00+02:00 to date", "$1,000 after 3 years at 7% compounding daily",
                     "if 2 > 1 then 5 else 6", "standard deviation of 1, 2, 3", "x = 5 km / 2 h in mph",
                     "workdays between Jan 1 and Feb 1", "200 g of flour to ml", "100 px at 326 ppi in cm",
                     "20 is what % of 80", "total last 5", "total of #food", "0b1010 & 0o17 as hex"] {
            for length in 1...line.count { csExercise(String(line.prefix(length))) }
        }
    },

    EngineCase("crash-safety-phrase-words-in-any-order") {
        // Every phrase lane cuts the line between the words it found; out
        // of order, the cut is an inverted range.
        var tax = TaxPreferences.defaults
        tax.preset = "DE"
        tax.name = "VAT"
        tax.ratePercent = 19
        for line in ["what will be worth in 2030", "what is worth in 2020", "what was worth in 1990",
                     "$5 is worth what in from 1990", "$5 worth from 1990", "value of in 1990",
                     "value of from 1990", "what is from 1990", "$5 is worth what in 2020 from 1990",
                     "$5 returned invested $6", "annual return on returned invested", "interest on after",
                     "monthly repayment on over years at", "random number between and", "after for $5",
                     "distance between and", "time difference between and", "workdays between and",
                     "with VAT", "VAT on", "on VAT $5", "income tax on", "temperature in", "in  weather",
                     "İİİİİİ to km", "İ in İ", "ßßß° N, İ° E", "İİİ after 3 years at 7%", "ŉ as hex",
                     "ﬁﬁﬁ in m", "5 İ to m", "İ = 5 km to m", "$5 from İİİİ is worth what in 2020"] {
            for context in [NumberFormatContext.legacy, csWest] {
                _ = resolveSheet(content: line, lineIDs: [UUID()], references: [], rates: csRates,
                                 decimalPlaces: 10, now: csNow, calendar: csCalendar, context: context,
                                 financial: FinancialContext.app(tax: tax))
                csExercise(line, context: context)
            }
        }
        // The phrases themselves still work.
        guard case .money? = resolveSheet(content: "$100 from 1990 is worth what in 2020",
                                          lineIDs: [UUID()], references: [], rates: csRates,
                                          decimalPlaces: 10, now: csNow, calendar: csCalendar,
                                          financial: FinancialContext.app(tax: tax)).lines.last?.result else {
            throw CaseFailure(message: "the CPI phrase still answers")
        }
    },

    // MARK: Documents from disk

    EngineCase("crash-safety-duplicate-line-ids-are-repaired") {
        let a = UUID(), b = UUID()
        let display = [AnswerDisplayPreference(lineID: a, decimalPlaces: 2)]
        let highlights = [LineHighlightPreference(lineID: a, color: .yellow)]
        let sheet = Sheet(title: "t", content: "1\n2\n3", lineIDs: [a, a, b],
                          references: [], answerDisplay: display, highlights: highlights)
        try expectEqual(sheet.lineIDs.count, 3)
        try expectEqual(Set(sheet.lineIDs).count, 3, "IDs are unique again")
        try expectEqual(sheet.lineIDs[0], a, "the first owner keeps the ID")
        try expectEqual(sheet.lineIDs[2], b)
        try expectEqual(sheet.answerDisplay, display, "its override survives")
        try expectEqual(sheet.highlights, highlights)
        // The same through the store and the document decoder.
        var object = try JSONSerialization.jsonObject(with: JSONEncoder().encode(sheet)) as! [String: Any]
        object["lineIDs"] = [a.uuidString, a.uuidString, b.uuidString]
        let decoded = try JSONDecoder().decode(Sheet.self,
                                               from: JSONSerialization.data(withJSONObject: object))
        try expectEqual(Set(decoded.lineIDs).count, 3, "decoded IDs are unique")
        // Every consumer tolerates a raw duplicate table too.
        _ = AnswerDisplay.sanitize(display, lineIDs: [a, a])
        _ = LineHighlightPreference.sanitize(highlights, lineIDs: [a, a])
    },

    // MARK: Depth and length

    EngineCase("crash-safety-deep-nesting-never-overflows-the-stack") {
        let n = 60_000
        func r(_ s: String) -> String { String(repeating: s, count: n) }
        for line in [r("(") + "1" + r(")"), r("("), r("-") + "1", r("- ") + "1", r("!") + "true",
                     r("not ") + "true", "1" + r("^1"), r("abs(") + "1" + r(")"),
                     r("(") + "1 km" + r(")"), r("-") + "1 km", r("(") + "0x1" + r(")"),
                     r("(") + "$1" + r(")"), r("if true then ") + "1", r("1"), r("word "),
                     r("(") + csMarker + r(")"), r("-") + csMarker, "1 " + r("(") + "m"] {
            _ = csRows("5\n" + line)
            _ = InputFormatting.formatDocument(line, prefs: .defaults)
            _ = SyntaxClassifier.spans(for: line, rates: csRates, decimalPlaces: 10)
            _ = Sheet.autoTitle(from: line, fallback: "x")
            _ = NotebookFormatting.canonicalDocument(line)
        }
    },
    EngineCase("crash-safety-line-budget-boundaries") {
        let limit = LineBudget.maxLength
        let fits = "1" + String(repeating: " ", count: limit - 3) + "+1"
        try expectEqual((fits as NSString).length, limit)
        try expectEqual(csRows(fits).last?.result, .number(value: 2, unit: nil), "at the limit")
        try expectEqual(csRows(fits + " ").last?.result, .skip, "past the limit the row is prose")
        let depth = LineBudget.maxDepth
        func nested(_ k: Int) -> String {
            String(repeating: "(", count: k) + "1" + String(repeating: ")", count: k)
        }
        try expectEqual(csRows(nested(depth)).last?.result, .number(value: 1, unit: nil), "deepest nesting")
        try expectEqual(csRows(nested(depth + 1)).last?.result, .skip, "deeper is prose")
        try expect(LineBudget.accepts(String(repeating: "(1) + ", count: 400) + "1"),
                   "many groups side by side are not deep")
        try expect(LineBudget.accepts("1" + String(repeating: " - 1", count: 900)),
                   "a long sum is not deep")
        // Neighbours of an over-long line still evaluate, 1:1.
        let rows = csRows("1 + 1\n" + nested(depth + 1) + "\n2 + 2")
        try expectEqual(rows.count, 3)
        try expectEqual(rows[2].result, .number(value: 4, unit: nil))
        // The line keeps its text: the pass never touches it.
        let long = String(repeating: "word 12345 ", count: 1_000)
        try expectEqual(InputFormatting.formatDocument(long, prefs: .defaults).text, long)
    },
    EngineCase("crash-safety-a-paragraph-never-freezes-the-editor") {
        // Quadratic phrase matching made 800 words cost seconds per
        // keystroke. The bound is generous: a debug build needs ~0.1 s.
        let paragraph = String(repeating: "word ", count: 800)
        let start = Date()
        _ = csRows(paragraph)
        _ = InputFormatting.formatDocument(paragraph, prefs: .defaults)
        _ = SyntaxClassifier.spans(for: paragraph, rates: csRates, decimalPlaces: 10)
        let elapsed = Date().timeIntervalSince(start)
        try expect(elapsed < 3, "a paragraph took \(elapsed) s")
        // Phrases over declared names keep matching.
        let rows = csRows("x = 200\n10% of x")
        try expectEqual(rows[1].result, .number(value: 20, unit: nil))
    },
    EngineCase("crash-safety-unit-exponents-never-overflow") {
        let vector = DimensionVector(l: 120)
        try expect(vector.adding(DimensionVector(l: 10)) == nil, "product overflow is refused")
        try expect(DimensionVector(l: -120).subtracting(DimensionVector(l: 10)) == nil, "quotient too")
        try expectEqual(vector.adding(DimensionVector(l: 5)), DimensionVector(l: 125))
        for unit in [Array(repeating: "m^3", count: 60).joined(separator: "*"),
                     Array(repeating: "acre", count: 80).joined(separator: "*")] {
            _ = UnitCatalog.resolveExpression(unit)
            _ = UnitResolver.resolve([UserUnitDefinition(name: "zork", definition: "2 " + unit)],
                                     constants: [])
            csExercise("1 \(unit) to m")
        }
    },
]
