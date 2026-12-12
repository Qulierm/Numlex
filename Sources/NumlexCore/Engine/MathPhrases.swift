import Foundation

/// Everyday wording for arithmetic: `square root of 25`, `average of 5
/// and 11`, `20 divided by 4`, `subtract 5 from 20`.
///
/// A phrase has no arithmetic of its own. It is parsed into words and
/// operands and spelled in the notation the engine already evaluates
/// (`sqrt(25)`, `average(5, 11)`), so money, units, names, percentages
/// and rounding behave as if the notation had been typed. The sheet text
/// is never changed.
///
/// A phrase counts only where an operand can start and only with its
/// operands present: `I ran 3 times a day` holds none. A declared name
/// that contains a phrase word keeps its meaning.
public enum MathPhrases {

    struct Rewrite {
        /// Spellings to try in order. Functions take plain numbers only,
        /// so averages, sums and differences also have an operator form.
        let candidates: [String]
        /// The phrase words, UTF-16 ranges in the original line.
        let keywords: [NSRange]
        /// Every other word is a name, unit or function: the line is an
        /// expression, so its failure is final.
        let isStrict: Bool
    }

    static func rewrite(_ line: String, env: TypedEnv,
                        context: NumberFormatContext) -> Rewrite? {
        guard mentionsPhraseWord(line) else { return nil }
        var head = "", body = line
        if let split = BooleanLogic.assignmentSplit(line) {
            head = split.lhs + "= "
            body = split.rhs
        }
        let offset = line.utf16.count - body.utf16.count
        var parsed: [PhraseParser] = []
        for form in PhraseParser.Form.allCases {
            var parser = PhraseParser(body, env: env, context: context, form: form)
            guard parser.parseLine(), LineBudget.accepts(head + parser.output) else { return nil }
            parsed.append(parser)
            if !parser.dependsOnForm { break }
        }
        return Rewrite(
            candidates: parsed.map { head + $0.output },
            keywords: parsed[0].keywords.map {
                NSRange(location: $0.location + offset, length: $0.length)
            },
            isStrict: !parsed[0].sawUnknownWord)
    }

    /// The answer of a line that contains a phrase; nil leaves the line to
    /// the other lanes.
    static func evaluate(_ line: String, env: inout TypedEnv, context: NumberFormatContext,
                         _ evaluateLine: (String, inout TypedEnv) -> LineResult?) -> LineResult? {
        guard let rewrite = rewrite(line, env: env, context: context) else { return nil }
        var failure: LineResult?
        for (index, candidate) in rewrite.candidates.enumerated() {
            var trial = env
            let result = evaluateLine(candidate, &trial)
            switch result {
            case nil, .skip, .blank:
                continue
            case .error:
                if failure == nil { failure = result }
                continue
            default:
                break
            }
            // `difference between $5 and $11` is $6: the last form swaps
            // the sides.
            if index == 1, rewrite.candidates.count == 3, isNegative(result) { continue }
            env = trial
            return result
        }
        return rewrite.isStrict ? failure ?? .error(message: "Invalid expression") : nil
    }

    private static func isNegative(_ result: LineResult?) -> Bool {
        switch result {
        case .number(let v, _, _, _), .money(let v, _), .variable(_, let v, _, _): return v < 0
        default: return false
        }
    }

    /// The cheap gate: almost no line has a phrase.
    private static func mentionsPhraseWord(_ line: String) -> Bool {
        var word: [UInt8] = []
        func hit() -> Bool { !word.isEmpty && gate.contains(word) }
        for c in line.utf8 {
            if (0x41...0x5A).contains(c) || (0x61...0x7A).contains(c) {
                word.append(c | 0x20)
            } else {
                if hit() { return true }
                word.removeAll(keepingCapacity: true)
            }
        }
        return hit()
    }

    private static let gate: Set<[UInt8]> = Set([
        "root", "sqrt", "square", "cube", "squared", "cubed", "power",
        "half", "third", "thirds", "quarter", "quarters", "double", "triple", "twice",
        "absolute", "sine", "cosine", "tangent", "log", "logarithm",
        "average", "mean", "avg", "sum", "product", "median", "deviation",
        "max", "maximum", "largest", "biggest", "highest", "greatest",
        "min", "minimum", "smallest", "lowest", "least",
        "difference", "add", "subtract", "multiply", "divide", "round", "rounded",
        "plus", "minus", "times", "multiplied", "divided", "percent",
    ].map { Array($0.utf8) })
}

// MARK: - Parser

private struct PhraseParser {

    /// How a list or a difference is spelled (see `Rewrite.candidates`).
    enum Form: CaseIterable { case function, operators, swapped }

    private enum Kind { case word, name, number, space, symbol }
    private struct Token {
        let kind: Kind
        let text: String
        /// Lowercased; phrase words are compared against it.
        let key: String
        let range: NSRange
    }
    private enum Previous { case start, operand, unknown }

    private let tokens: [Token]
    private let separator: Character
    private let form: Form
    private var i = 0
    private var depth = 0
    /// Nested phrases that fail are retried as the next reading at every
    /// level. The budget, counted in tokens read, keeps a hostile line
    /// linear: past it the line is left to the other lanes.
    private var budget: Int

    private(set) var output = ""
    private(set) var keywords: [NSRange] = []
    private(set) var dependsOnForm = false
    private(set) var sawUnknownWord = false

    init(_ text: String, env: TypedEnv, context: NumberFormatContext, form: Form) {
        self.form = form
        separator = context.argumentSeparator.first ?? ","
        tokens = Self.lex(text, env: env, context: context, separator: separator)
        budget = 200 + 8 * tokens.count
    }

    // MARK: Line

    /// One whole right-hand side. False when it holds no phrase or cannot
    /// be read to its end.
    mutating func parseLine() -> Bool {
        skipSpaces()
        // `what is …?` is only framing.
        for opening in [["what", "is"], ["what's"], ["calculate"]] where match(opening) { break }
        guard let text = match(["round"], unlessCall: true) ? roundPhrase() : expression() else {
            return false
        }
        skipSpaces()
        if i < tokens.count, tokens[i].text == "?" { i += 1; skipSpaces() }
        guard i == tokens.count, !keywords.isEmpty else { return false }
        output = text
        return true
    }

    /// `round 10/3 to 2 decimals`, after `round`.
    private mutating func roundPhrase() -> String? {
        skipSpaces()
        guard operandStartsHere(), let value = expression(until: ["to"]) else { return nil }
        guard match(["to"]) else { return "round(\(value))" }
        return precision().map { "round(\(value)\(separator) \($0))" }
    }

    /// `2 decimals`, `the nearest hundred`, after `to`.
    private mutating func precision() -> String? {
        _ = match(["the"])
        _ = match(["nearest"])
        let names: [([String], Int)] = [
            (["whole", "number"], 0), (["integer"], 0), (["one"], 0), (["ten"], -1),
            (["hundred"], -2), (["thousand"], -3), (["million"], -6),
        ]
        for (words, digits) in names where match(words) { return String(digits) }
        skipSpaces()
        guard i < tokens.count, tokens[i].kind == .number, let digits = Int(tokens[i].text) else { return nil }
        let mark = i
        i += 1
        for unit in [["decimal", "places"], ["decimal", "place"], ["decimals"], ["decimal"],
                     ["places"], ["digits"]] where match(unit) {
            return String(digits)
        }
        i = mark
        return nil
    }

    // MARK: Expression

    /// Copies an expression, spelling the phrases in it, up to the end, a
    /// `)`, a word in `until` or — in a list — the next item.
    private mutating func expression(until stops: Set<String> = [], inList: Bool = false) -> String? {
        depth += 1
        budget -= 1
        defer { depth -= 1 }
        guard depth <= 32, budget > 0 else { return nil }
        var out = "", previous = Previous.start, isNumeric = false
        loop: while i < tokens.count {
            budget -= 1
            guard budget > 0 else { return nil }
            let t = tokens[i]
            switch t.kind {
            case .space:
                out += t.text
                i += 1
                continue
            case .number, .name:
                if previous == .start, let root = nthRoot() {
                    out += root
                    previous = .operand
                    isNumeric = true
                    continue
                }
                // A single name or a literal can be raised to a power.
                out += t.text
                i += 1
                previous = .operand
                isNumeric = true
                continue
            case .symbol:
                if t.text == ")" { break loop }
                if t.text == "?" { break loop }
                if inList, t.text == String(separator) { break loop }
                if t.text == "(" {
                    guard let group = group() else { return nil }
                    out += group
                    previous = .operand
                    isNumeric = true
                    continue
                }
                out += t.text
                i += 1
                // `$` and `%` belong to the operand beside them.
                if "+-−–*/×÷·^=<>!&|,;:".contains(t.text) {
                    previous = .start
                    isNumeric = false
                }
                continue
            case .word:
                break
            }
            if stops.contains(t.key) || inList && t.key == "and" { break loop }
            if previous == .start {
                let mark = i
                if let phrase = prefixPhrase() {
                    out += phrase
                    previous = .operand
                    isNumeric = true
                    continue
                }
                i = mark
            } else {
                if let symbol = infixWord() {
                    out += symbol
                    previous = .start
                    isNumeric = false
                    continue
                }
                if isNumeric, let power = match(["squared"]) ? "^2" : match(["cubed"]) ? "^3" : nil {
                    out = Self.trimmed(out) + power
                    continue
                }
                if isNumeric, !Self.trimmed(out).hasSuffix("%"), match(["percent"]) {
                    out = Self.trimmed(out) + "%"
                    continue
                }
                if previous == .operand, let digits = roundedSuffix() {
                    out = "round(\(Self.trimmed(out))\(separator) \(digits))"
                    continue
                }
            }
            out += t.text
            i += 1
            if Self.connectives.contains(t.key) {
                previous = .start
            } else if MathFunctions.isKnown(t.key) || Self.isUnit(t.text) {
                previous = .operand
            } else {
                previous = .unknown
                if !Self.knownWords.contains(t.key) { sawUnknownWord = true }
            }
            isNumeric = false
        }
        let text = Self.trimmed(out)
        return text.isEmpty ? nil : text
    }

    private mutating func group() -> String? {
        i += 1
        guard let inside = expression(), i < tokens.count, tokens[i].text == ")" else { return nil }
        i += 1
        return "(\(inside))"
    }

    /// `plus`, `divided by`, … with an operand after it.
    private mutating func infixWord() -> String? {
        let words: [([String], String)] = [
            (["plus"], "+"), (["minus"], "-"), (["times"], "×"),
            (["multiplied", "by"], "×"), (["divided", "by"], "/"),
            (["to", "the", "power", "of"], "^"),
        ]
        let mark = i, marked = keywords.count
        for (phrase, symbol) in words where match(phrase) {
            skipSpaces()
            if operandStartsHere() { return symbol + " " }
            i = mark
            keywords.removeSubrange(marked...)
            return nil
        }
        return nil
    }

    private mutating func roundedSuffix() -> String? {
        let mark = i, marked = keywords.count
        guard match(["rounded"]) else { return nil }
        guard match(["to"]) else { return "0" }
        if let digits = precision() { return digits }
        i = mark
        keywords.removeSubrange(marked...)
        return nil
    }

    /// Whether a value can begin at the cursor: prose after a phrase word
    /// (`3 times a day`) is not an operand.
    private func operandStartsHere() -> Bool {
        guard i < tokens.count else { return false }
        let t = tokens[i]
        switch t.kind {
        case .number, .name: return true
        case .space: return false
        case .symbol: return "(-−+".contains(t.text) || Self.isCurrencySymbol(t.text)
        case .word:
            return MathFunctions.isKnown(t.key) || phraseWordsStartHere()
        }
    }

    /// Looks only at the words; whether the phrase has its operands is
    /// decided when it is parsed.
    private func phraseWordsStartHere() -> Bool {
        var probe = self
        for article in Self.articles where probe.match([article]) { break }
        probe.skipSpaces()
        if probe.i < tokens.count, tokens[probe.i].kind == .number { return true }
        return Self.phrases.contains { phrase in
            var words = probe
            return words.match(phrase.words, unlessCall: true)
                && (!phrase.needsOf || words.match(["of"]))
        }
    }

    // MARK: Prefix phrases

    private enum Operation: Sendable {
        /// Around one operand: text before and after it.
        case wrap(String, String)
        case list(String)
        case difference
        case pair(connectors: Set<String>, @Sendable (String, String) -> String)
    }

    /// `of`: whether the word is required after the phrase.
    private static let phrases: [(words: [String], needsOf: Bool, operation: Operation)] = [
        (["square", "root"], false, .wrap("sqrt(", ")")),
        (["sqrt"], false, .wrap("sqrt(", ")")),
        (["cube", "root"], false, .wrap("(", ")^(1/3)")),
        (["fourth", "root"], false, .wrap("(", ")^(1/4)")),
        (["fifth", "root"], false, .wrap("(", ")^(1/5)")),
        (["square"], true, .wrap("(", ")^2")),
        (["cube"], true, .wrap("(", ")^3")),
        (["half"], true, .wrap("((", ") / 2)")),
        (["third"], true, .wrap("((", ") / 3)")),
        (["quarter"], true, .wrap("((", ") / 4)")),
        (["two", "thirds"], true, .wrap("((", ") × 2 / 3)")),
        (["three", "quarters"], true, .wrap("((", ") × 3 / 4)")),
        (["double"], false, .wrap("((", ") × 2)")),
        (["twice"], false, .wrap("((", ") × 2)")),
        (["triple"], false, .wrap("((", ") × 3)")),
        (["absolute", "value"], true, .wrap("abs(", ")")),
        (["sine"], true, .wrap("sin(", ")")),
        (["cosine"], true, .wrap("cos(", ")")),
        (["tangent"], true, .wrap("tan(", ")")),
        (["natural", "logarithm"], true, .wrap("ln(", ")")),
        (["natural", "log"], true, .wrap("ln(", ")")),
        (["logarithm"], true, .wrap("log(", ")")),
        (["log"], true, .wrap("log(", ")")),
        (["average"], false, .list("average")),
        (["mean"], false, .list("average")),
        (["avg"], false, .list("average")),
        (["sum"], false, .list("sum")),
        (["product"], true, .list("product")),
        (["median"], true, .list("median")),
        (["standard", "deviation"], true, .list("stdev")),
        (["maximum"], false, .list("max")),
        (["max"], false, .list("max")),
        (["largest"], true, .list("max")),
        (["biggest"], true, .list("max")),
        (["highest"], true, .list("max")),
        (["greatest"], true, .list("max")),
        (["minimum"], false, .list("min")),
        (["min"], false, .list("min")),
        (["smallest"], true, .list("min")),
        (["lowest"], true, .list("min")),
        (["least"], true, .list("min")),
        (["difference", "between"], false, .difference),
        (["add"], false, .pair(connectors: ["to"]) { "\($1) + \($0)" }),
        (["add"], false, .pair(connectors: ["and"]) { "\($0) + \($1)" }),
        (["subtract"], false, .pair(connectors: ["from"]) { "\($1) - \($0)" }),
        (["multiply"], false, .pair(connectors: ["by", "and"]) { "(\($0)) × (\($1))" }),
        (["divide"], false, .pair(connectors: ["by"]) { "(\($0)) / (\($1))" }),
    ]

    private mutating func prefixPhrase() -> String? {
        depth += 1
        budget -= 1
        defer { depth -= 1 }
        guard depth <= 32, budget > 0 else { return nil }
        let start = i, marked = keywords.count
        for article in Self.articles where match([article]) { break }
        let afterArticle = i, markedArticle = keywords.count
        if let text = logBase() ?? nthRoot() { return text }
        for phrase in Self.phrases {
            i = afterArticle
            keywords.removeSubrange(markedArticle...)
            guard match(phrase.words, unlessCall: true) else { continue }
            let hasOf = match(["of"])
            if phrase.needsOf, !hasOf { continue }
            if let text = spell(phrase.operation, hasOf: hasOf) { return text }
        }
        i = start
        keywords.removeSubrange(marked...)
        return nil
    }

    private mutating func spell(_ operation: Operation, hasOf: Bool) -> String? {
        switch operation {
        case .wrap(let before, let after):
            return primary().map { before + $0 + after }
        case .list(let function):
            guard let items = list(), hasOf || items.count > 1 else { return nil }
            let joined = items.joined(separator: "\(separator) ")
            let terms = items.map { "(\($0))" }
            switch function {
            case "product":
                return "(" + terms.joined(separator: " × ") + ")"
            case "sum", "average":
                // `10% and 20%` average to 15%, not to 0.15.
                let percents = items.compactMap { $0.hasSuffix("%") ? Self.literal($0.dropLast()) : nil }
                if percents.count == items.count {
                    return "\(function)(\(percents.joined(separator: "\(separator) ")))%"
                }
                dependsOnForm = true
                guard form != .function else { return "\(function)(\(joined))" }
                let total = "(" + terms.joined(separator: " + ") + ")"
                return function == "sum" ? total : "(\(total) / \(items.count))"
            default:
                return "\(function)(\(joined))"
            }
        case .difference:
            guard let items = list(), items.count == 2 else { return nil }
            dependsOnForm = true
            switch form {
            case .function: return "abs((\(items[0])) - (\(items[1])))"
            case .operators: return "((\(items[0])) - (\(items[1])))"
            case .swapped: return "((\(items[1])) - (\(items[0])))"
            }
        case .pair(let connectors, let spell):
            guard let first = expression(until: connectors), i < tokens.count,
                  connectors.contains(tokens[i].key), match([tokens[i].key]) else { return nil }
            skipSpaces()
            guard operandStartsHere(), let second = expression() else { return nil }
            return spell(first, second)
        }
    }

    /// `4th root of 16`.
    private mutating func nthRoot() -> String? {
        skipSpaces()
        let mark = i, marked = keywords.count
        defer { if i == mark { keywords.removeSubrange(marked...) } }
        guard i < tokens.count, tokens[i].kind == .number else { return nil }
        let ordinal = tokens[i]
        guard let suffix = ["st", "nd", "rd", "th"].first(where: ordinal.key.hasSuffix),
              let n = Int(ordinal.key.dropLast(suffix.count)), n > 0 else { return nil }
        i += 1
        keywords.append(ordinal.range)
        if match(["root"]) {
            _ = match(["of"])
            if let value = primary() { return "(\(value))^(1/\(n))" }
        }
        i = mark
        return nil
    }

    /// `log base 2 of 8`.
    private mutating func logBase() -> String? {
        let mark = i, marked = keywords.count
        if match(["log", "base"]) || match(["logarithm", "base"]),
           let base = primary(), match(["of"]), let value = primary() {
            return "log(\(value)\(separator) \(base))"
        }
        i = mark
        keywords.removeSubrange(marked...)
        return nil
    }

    /// `5, 6 and 7`: whole expressions between separators.
    private mutating func list() -> [String]? {
        var items: [String] = []
        while true {
            skipSpaces()
            guard operandStartsHere(), let item = expression(inList: true) else { return nil }
            items.append(item)
            guard i < tokens.count, tokens[i].text == String(separator) || tokens[i].key == "and" else {
                return items
            }
            if tokens[i].text == String(separator) {
                i += 1
                _ = match(["and"])
            } else {
                _ = match(["and"])
            }
        }
    }

    /// One operand: a literal with its sign, currency or unit, a name, a
    /// call, a group or another phrase.
    private mutating func primary() -> String? {
        skipSpaces()
        guard operandStartsHere() else { return nil }
        var out = ""
        while i < tokens.count, tokens[i].kind == .symbol, tokens[i].text != "(" {
            guard "-−+".contains(tokens[i].text) || Self.isCurrencySymbol(tokens[i].text) else { return nil }
            out += tokens[i].text
            i += 1
        }
        guard i < tokens.count else { return nil }
        let t = tokens[i]
        switch t.kind {
        case .symbol:
            guard let group = group() else { return nil }
            out += group
        case .name:
            out += t.text
            i += 1
        case .number:
            if let root = nthRoot() {
                out += root
            } else {
                out += t.text
                i += 1
                appendUnit(to: &out)
            }
        case .word:
            if let phrase = prefixPhrase() {
                out += phrase
            } else {
                guard MathFunctions.isKnown(t.key) else { return nil }
                i += 1
                skipSpaces()
                guard i < tokens.count, tokens[i].text == "(", let arguments = group() else { return nil }
                out += t.text + arguments
            }
        case .space:
            return nil
        }
        while i < tokens.count {
            if tokens[i].text == "%" {
                out += "%"
                i += 1
            } else if !out.hasSuffix("%"), match(["percent"]) {
                out += "%"
            } else if match(["squared"]) {
                out += "^2"
            } else if match(["cubed"]) {
                out += "^3"
            } else if tokens[i].text == "^" {
                i += 1
                guard let power = primary() else { return nil }
                out += "^" + power
            } else {
                break
            }
        }
        return out
    }

    /// The currency or unit written after a number (`50 km/h`, `20 €`).
    private mutating func appendUnit(to out: inout String) {
        if i < tokens.count, Self.isCurrencySymbol(tokens[i].text) {
            out += tokens[i].text
            i += 1
            return
        }
        var k = i
        var gap = ""
        if k < tokens.count, tokens[k].kind == .space { gap = " "; k += 1 }
        guard k < tokens.count else { return }
        if Self.isCurrencySymbol(tokens[k].text) {
            out += gap + tokens[k].text
            i = k + 1
            return
        }
        guard tokens[k].kind == .word, !Self.reserved.contains(tokens[k].key),
              Self.isUnit(tokens[k].text) else { return }
        out += gap + tokens[k].text
        i = k + 1
        while i + 1 < tokens.count, tokens[i].text == "/", tokens[i + 1].kind == .word,
              Self.isUnit(tokens[i + 1].text) {
            out += "/" + tokens[i + 1].text
            i += 2
        }
    }

    // MARK: Words

    /// Consumes the words (any spacing between them) and records them as
    /// keywords. `unlessCall` leaves `sqrt(` and `round(` to the notation.
    private mutating func match(_ words: [String], unlessCall: Bool = false) -> Bool {
        var k = i
        var ranges: [NSRange] = []
        for word in words {
            while k < tokens.count, tokens[k].kind == .space { k += 1 }
            guard k < tokens.count, tokens[k].kind == .word, tokens[k].key == word else { return false }
            ranges.append(tokens[k].range)
            k += 1
        }
        if unlessCall, words.count == 1, MathFunctions.isKnown(words[0]) {
            var next = k
            while next < tokens.count, tokens[next].kind == .space { next += 1 }
            if next < tokens.count, tokens[next].text == "(" { return false }
        }
        i = k
        keywords += ranges
        return true
    }

    private mutating func skipSpaces() {
        while i < tokens.count, tokens[i].kind == .space { i += 1 }
    }

    private static let articles = ["the", "a", "one"]
    private static let connectives: Set<String> = ["of", "to", "in", "as", "per", "and", "or", "not",
                                                   "if", "then", "else", "off", "on", "xor"]
    private static let knownWords: Set<String> = ["today", "now", "tomorrow", "yesterday", "true", "false"]
    /// Words that are units elsewhere but join operands here (`in`).
    private static let reserved: Set<String> = connectives.union(["plus", "minus", "times", "by", "from"])

    private static func isUnit(_ word: String) -> Bool {
        isCurrencyCode(word) || UnitCatalog.resolveExpression(word) != nil
    }

    private static func isCurrencySymbol(_ text: String) -> Bool {
        text.unicodeScalars.count == 1 && text.unicodeScalars.first!.properties.generalCategory == .currencySymbol
    }

    private static func literal(_ text: Substring) -> String? {
        let number = trimmed(String(text))
        return !number.isEmpty && number.allSatisfy { $0.isNumber || ".,".contains($0) } ? number : nil
    }

    private static func trimmed(_ text: String) -> String {
        text.trimmingCharacters(in: .whitespaces)
    }

    // MARK: Lexer

    private static func lex(_ text: String, env: TypedEnv, context: NumberFormatContext,
                            separator: Character) -> [Token] {
        let chars = Array(text)
        var offsets = [0]
        for c in chars { offsets.append(offsets.last! + String(c).utf16.count) }
        var names: [Int: Int] = [:]
        for match in NamedValues.matches(in: text, env: env) {
            names[match.range.location] = NSMaxRange(match.range)
        }
        let groupsWithSpace = ([context.groupingSeparator] + context.inputGroupingSeparators)
            .contains { !$0.isEmpty && $0.allSatisfy(\.isWhitespace) }
        func digit(_ k: Int) -> Bool { k < chars.count && chars[k].isASCII && chars[k].isNumber }
        func threeDigits(from k: Int) -> Bool {
            digit(k) && digit(k + 1) && digit(k + 2) && !digit(k + 3)
        }
        var tokens: [Token] = []
        var k = 0
        while k < chars.count {
            let start = k
            let kind: Kind
            if let end = names[offsets[k]], let stop = offsets.firstIndex(of: end) {
                k = stop
                kind = .name
            } else if chars[k].isWhitespace {
                while k < chars.count, chars[k].isWhitespace { k += 1 }
                kind = .space
            } else if digit(k) || chars[k] == "." && digit(k + 1) {
                k += 1
                while k < chars.count {
                    let c = chars[k]
                    if FunctionCalls.isIdentChar(c) {
                        k += 1
                    } else if c == ",", separator == "," {
                        // `1,234` is one number, `5,11` two items.
                        guard FunctionCalls.isGroupingComma(chars, at: k) else { break }
                        k += 1
                    } else if c == "." || c == "," || c == "'" || c == "’", digit(k + 1) {
                        k += 1
                    } else if c.isWhitespace, groupsWithSpace, threeDigits(from: k + 1),
                              chars[k - 1].isNumber {
                        k += 1
                    } else {
                        break
                    }
                }
                kind = .number
            } else if chars[k].isLetter || chars[k] == "_" {
                while k < chars.count, FunctionCalls.isIdentChar(chars[k])
                        || "'’".contains(chars[k]) && k + 1 < chars.count && chars[k + 1].isLetter {
                    k += 1
                }
                kind = .word
            } else {
                k += 1
                kind = .symbol
            }
            let piece = String(chars[start..<k])
            tokens.append(Token(kind: kind, text: piece,
                                key: piece.lowercased().replacingOccurrences(of: "’", with: "'"),
                                range: NSRange(location: offsets[start], length: offsets[k] - offsets[start])))
        }
        return tokens
    }
}
