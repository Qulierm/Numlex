import Foundation

/// The words the prose fallback must never drop.
///
/// A line with one number and neutral prose reads as that number (`room
/// 101`, `5 apples + 3 apples`). That is only safe while the dropped words
/// carry no mathematical meaning of their own: dropping `million` from
/// `1 million` answers 1, dropping `sqrt` from `sqrt 16` answers 16. A line
/// that uses one of these words outside its grammar is an error instead.
enum MeaningfulWords {
    /// Functions that are not also everyday words (`max 5 people` and
    /// `round 2` are prose, `sqrt 16` is not), constants and magnitudes.
    private static let words: Set<String> = [
        "sqrt", "cbrt", "ln", "log10", "sin", "cos", "tan", "asin", "acos", "atan",
        "pow", "stdev", "pi", "tau",
        "dozen", "hundred", "thousand", "million", "billion", "trillion",
    ]

    /// `3pm`, `9 a.m.`: a clock reading, whose bare number is not its value.
    private static let clock = try? NSRegularExpression(
        pattern: #"\d\s*(?:am|pm|a\.m\.|p\.m\.)(?![A-Za-z0-9_])"#, options: .caseInsensitive)
    /// `1e400`: a literal the tokenizer refused, not a 1 with a word.
    private static let exponent = try? NSRegularExpression(
        pattern: #"(?<![A-Za-z0-9_])[0-9]+(?:\.[0-9]*)?[eE][+-]?[0-9]+(?![A-Za-z0-9_])"#)
    private static let word = try? NSRegularExpression(pattern: #"[A-Za-z_]\w*"#)

    static func present(in line: String, variables: [String: Double]) -> Bool {
        let ns = line as NSString
        let all = NSRange(location: 0, length: ns.length)
        if clock?.firstMatch(in: line, range: all) != nil
            || exponent?.firstMatch(in: line, range: all) != nil { return true }
        for match in word?.matches(in: line, range: all) ?? [] {
            let text = ns.substring(with: match.range)
            if variables[text] == nil, words.contains(text.lowercased()) { return true }
        }
        return false
    }
}
