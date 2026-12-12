import Foundation
import NumlexCore

/// Declared names in any alphabet behave exactly like Latin ones.
public let anyAlphabetNameCases: [EngineCase] = [
    EngineCase("names-cyrillic-calculate-like-latin") {
        let latin = """
        price = 100
        qty = 3
        price × qty
        price - 10
        price
        20% of price
        fee = 10%
        200 - fee
        cost = price × 2 + 5
        max(price, 30)
        sqrt(price)
        flag = price > 5
        cash = $500
        cash / qty
        len = 5 km
        len in m
        bits = 0xFF
        bits + 1
        price = price + 1
        """
        let names = ["price": "цена", "qty": "штук", "fee": "сбор", "cost": "итог", "flag": "флаг",
                     "cash": "деньги", "len": "длина", "bits": "биты"]
        let cyrillic = names.reduce(latin) { text, pair in
            text.replacingOccurrences(of: "\\b\(pair.key)\\b", with: pair.value,
                                      options: .regularExpression)
        }
        let expected = anyAlphabetAnswers(latin), actual = anyAlphabetAnswers(cyrillic)
        try expectEqual(actual, expected)
        try expect(!expected.contains(""), "every row answers")
        for (row, spans) in SyntaxClassifier.spans(for: cyrillic, rates: Rates(), decimalPlaces: 2).enumerated()
        where row < 4 {
            try expect(spans.contains { $0.role == .variable }, "names are painted on row \(row)")
        }
    },
    EngineCase("names-any-alphabet-multiword-and-decomposed") {
        try expectEqual(anyAlphabetAnswers("аренда дома = 100\nитог = аренда дома + 5\nитог"),
                        ["100", "105", "105"])
        try expectEqual(anyAlphabetAnswers("monthly rent = 100\ntotal1 = monthly rent + 5"), ["100", "105"])
        try expectEqual(anyAlphabetAnswers("größe = 4\ngröße × 2\n价格 = 8\n价格 × 2"), ["4", "8", "8", "16"])
        // `й` as one unit and as a letter with a combining mark.
        try expectEqual(anyAlphabetAnswers("и\u{0306}од = 3\nйод + 1"), ["3", "4"])
    },
    EngineCase("names-prose-without-declared-words-stays-quiet") {
        try expectEqual(anyAlphabetAnswers("привет мир\nСамолет\nцена = 5\nэта цена высокая\nцена высокая - да"),
                        ["", "", "5", "", ""])
        try expectEqual(anyAlphabetAnswers("a = 2\nb = 3\na × b\na b\na -\nthis - that"),
                        ["2", "3", "6", "", "", ""])
    },
]

private func anyAlphabetAnswers(_ text: String) -> [String] {
    let ids = text.components(separatedBy: "\n").map { _ in UUID() }
    return resolveSheet(content: text, lineIDs: ids, references: [], rates: Rates(), decimalPlaces: 2)
        .lines.map {
            if case .error = $0.result { return "" }
            return AnswerDisplay.text(for: $0.result, decimalPlaces: 2, context: .legacy) ?? ""
        }
}
