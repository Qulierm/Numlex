import Foundation
import NumlexCore

/// Everyday wording answers exactly like the notation it stands for.
public let mathPhraseCases: [EngineCase] = [
    EngineCase("phrases-answer-like-the-notation") {
        let pairs = [
            ("square root of 25", "5"), ("square root 25", "5"), ("Square Root of 1,024", "32"),
            ("the square root of 9 + 16", "19"), ("square root of (9 + 16)", "5"),
            ("cube root of 27", "3"), ("4th root of 16", "2"), ("the 3rd root of 27 plus 1", "4"),
            ("average of 5 and 11", "8"), ("average 5 and 11", "8"), ("average of 5, 6, and 13", "8"),
            ("sum of 5, 6 and 7", "18"), ("product of 3, 4 and 5", "60"), ("median of 5, 11 and 12", "11"),
            ("largest of 3, 9 and 4", "9"), ("min of 3 and 9", "3"), ("max 5 and 7", "7"),
            ("difference between 5 and 11", "6"), ("half of half of 100", "25"), ("100 / half of 50", "4"),
            ("a quarter of 80", "20"), ("two thirds of 90", "60"), ("double the square root of 16", "8"),
            ("5 plus 3 times 2", "11"), ("(5 plus 3) times 2", "16"), ("20 divided by 4", "5"),
            ("5 squared", "25"), ("3 cubed minus 1", "26"), ("2 to the power of 8", "256"),
            ("20 percent of 50", "10"), ("10 percent off 200", "180"), ("add 5% to 200", "210"),
            ("subtract 5 from 20", "15"), ("multiply 5 by 6", "30"), ("divide 20 by 4", "5"),
            ("round 10/3 to 2 decimals", "3.33"), ("10/3 rounded to 1 decimal place", "3.3"),
            ("1234 rounded to the nearest hundred", "1,200"), ("round 3.7", "4"),
            ("log base 2 of 8", "3"), ("absolute value of -5", "5"),
            ("what is 5 plus 3?", "8"), ("What’s the average of 5 and 11?", "8"),
        ]
        for (line, answer) in pairs {
            try expectEqual(phraseAnswers(line), [answer], line)
        }
    },
    EngineCase("phrases-keep-money-units-percentages-and-names") {
        let pairs = [
            ("average of $5 and $11", "$8.00"), ("sum of $5 and $6", "$11.00"), ("twice $25", "$50.00"),
            ("difference between $5 and $11", "$6.00"), ("half of 50 km/h", "25 km/h"),
            ("average of 5 km and 11 km", "8 km"), ("5 km plus 3 km", "8 km"),
            ("average of 10% and 20%", "15%"),
        ]
        for (line, answer) in pairs {
            try expectEqual(phraseAnswers(line), [answer], line)
        }
        try expectEqual(phraseAnswers("цена = $40\nhalf of цена\nx = square root of 16\naverage of x and 10\ntotal cost = sum of цена and $10\ntotal cost times 2"),
                        ["$40.00", "$20.00", "4", "7", "$50.00", "$100.00"])
        // A name that holds a phrase word is that name.
        try expectEqual(phraseAnswers("average rent = 100\naverage rent plus 5\ndouble = 3\ndouble + 1"),
                        ["100", "105", "3", "4"])
        let comma = NumberFormatContext.resolve(RegionalNumberPreferences(
            region: .westernEurope, convertForeignOnPaste: false, showThousandsSeparator: true,
            useCompactNotation: false))
        try expectEqual(phraseAnswers("average of 1,5 and 2,5\naverage of 1,5; 2,5 and 5", context: comma),
                        ["2", "3"])
    },
    EngineCase("phrases-leave-prose-and-broken-phrases-alone") {
        for line in ["3 times a day", "iPhone 15 plus", "half past 5", "minimum wage 15", "round trip 500",
                     "double room 200", "sum insured 5000", "9.8 meters per second squared"] {
            let number = line.components(separatedBy: " ").first { Double($0) != nil }!
            let answer = phraseAnswers(line)[0]
            try expect(answer.replacingOccurrences(of: ",", with: "").hasPrefix(number), "\(line): \(answer)")
        }
        // A failed phrase never falls back to the number inside it.
        for line in ["square root of -4", "12 divided by 0", "half of", "average of"] {
            try expectEqual(phraseAnswers(line), [""], line)
        }
        // Nesting is bounded.
        for phrase in ["half of ", "add ", "average of 5 and ", "the square root of (", "5 plus "] {
            _ = phraseAnswers(String(repeating: phrase, count: 200) + "5")
            _ = phraseAnswers(String(repeating: phrase, count: 200) + "cats")
        }
    },
    EngineCase("phrases-accept-answer-tokens-and-paint-their-words") {
        let text = "$10\n$20\naverage of \u{FFFC} and \u{FFFC}\nt = half of \u{FFFC}\nt plus $1"
        let ids = text.components(separatedBy: "\n").map { _ in UUID() }
        let ns = text as NSString
        var references: [AnswerReference] = []
        var from = 0
        for source in [0, 1, 1] {
            let at = ns.range(of: "\u{FFFC}", range: NSRange(location: from, length: ns.length - from)).location
            references.append(AnswerReference(sourceLineID: ids[source], labelLine: source + 1, location: at))
            from = at + 1
        }
        let rows = resolveSheet(content: text, lineIDs: ids, references: references, rates: Rates(),
                                decimalPlaces: 2).lines
        try expectEqual(rows.map { AnswerDisplay.text(for: $0.result, decimalPlaces: 2, context: .legacy) ?? "" },
                        ["$10.00", "$20.00", "$15.00", "$10.00", "$11.00"])
        let line = "average of 5 and 11"
        let words = SyntaxClassifier.spans(for: line, rates: Rates(), decimalPlaces: 2)[0]
            .filter { $0.role == .specifier }.map { (line as NSString).substring(with: $0.range) }
        try expectEqual(words, ["average", "of", "and"])
    },
]

private func phraseAnswers(_ text: String, context: NumberFormatContext = .legacy) -> [String] {
    let ids = text.components(separatedBy: "\n").map { _ in UUID() }
    return resolveSheet(content: text, lineIDs: ids, references: [], rates: Rates(), decimalPlaces: 2,
                        context: context).lines.map {
        if case .error = $0.result { return "" }
        return AnswerDisplay.text(for: $0.result, decimalPlaces: 2, context: context) ?? ""
    }
}
