import Foundation

/// Pure, testable canonical formatting for mathematical notebook lines.
///
/// The canonical form:
/// - writes the actual multiplication sign `×` instead of `*`;
/// - keeps exactly ONE space around binary `+`, `-`, `×`, `/`, `^` and
///   the assignment `=`;
/// - keeps unary `+`/`-` attached to their operand (`-5`, `x × -2`,
///   `-(2 + 3)`);
/// - keeps postfix `%` attached (`50%`);
/// - never puts a space just inside parentheses;
/// - collapses redundant whitespace but preserves leading indentation,
///   and preserves the original adjacency of tokens that carry no
///   spacing rule (e.g. `2(3)` stays tight, `2 (3)` keeps its space).
///
/// Only lines the evaluator treats as mathematical are ever touched:
/// plain numbers, variable assignments and evaluation errors (which
/// always contain a digit). Prose, `#` comments, `//` titles, blank
/// lines and conversion phrases (`10 cm to m`) come back byte-identical.
public enum NotebookFormatting {

    // MARK: - Public API

    /// Canonical form of one line plus a UTF-16 insertion-point map from
    /// the original line to the result (`map` has `line`'s UTF-16 length
    /// plus one entries). Natural lines get the bounded operator
    /// canonicalization (never nil); returns `nil` when the line must be
    /// left untouched (prose, comment, title, blank, conversion).
    public static func canonicalLine(_ line: String,
                                     rates: Rates = Rates(),
                                     decimalPlaces: Int = 7,
                                     context: NumberFormatContext = .legacy) -> (text: String, map: [Int])? {
        let env = TypedEnv()
        if isNaturalShape(line, env: env) {
            return naturalOperatorCanonical(line)
        }
        if isMathematical(line, env: env, rates: rates, decimalPlaces: decimalPlaces,
                          context: context) {
            let text = canonicalMathText(line)
            return (text, insertionMap(from: line, to: text))
        }
        // A money result that is not in natural shape (a reference to a
        // single-identifier money name) gets the bounded natural pass.
        var env2 = env
        if case .money? = evalLineTyped(line, env: &env2, rates: rates,
                                        decimalPlaces: decimalPlaces,
                                        now: Date(), calendar: Calendar.current,
                                        context: context) {
            return naturalOperatorCanonical(line)
        }
        return nil
    }

    /// One canonical pass over a whole document, following the same
    /// top-down TYPED environment flow the evaluator and the answer
    /// column use. Untouched lines come back byte-identical; natural
    /// lines (money assignments, rate lines, named references, token
    /// expressions — even incomplete prefixes typed mid-edit) get the
    /// BOUNDED operator canonicalization only: `*` becomes `×`, binary
    /// operators get exactly one space on each side, everything else —
    /// prose, currency adjacency, compact suffixes, time words, terminal
    /// punctuation, U+FFFC markers, unrelated whitespace — is preserved
    /// byte-for-byte.
    public static func canonicalDocument(_ content: String,
                                         rates: Rates = Rates(),
                                         decimalPlaces: Int = 7,
                                         context: NumberFormatContext = .legacy) -> String {
        var env = TypedEnv()
        let lines = content.components(separatedBy: "\n")
        var out: [String] = []
        for line in lines {
            guard LineBudget.accepts(line) else {
                out.append(line)
                continue
            }
            if isNaturalShape(line, env: env) {
                // Advance the shared top-down environment exactly like
                // the evaluator: a natural assignment records its name
                // for the LATER lines, so names format and evaluate
                // consistently in the same pass.
                var lineEnv = env
                _ = evalLineTyped(line, env: &lineEnv, rates: rates,
                                  decimalPlaces: decimalPlaces,
                                  now: Date(), calendar: Calendar.current,
                                  context: context)
                env = lineEnv
                out.append(naturalOperatorCanonical(line).text)
                continue
            }
            if let result = evalLineTyped(line, env: &env, rates: rates,
                                          decimalPlaces: decimalPlaces,
                                          now: Date(), calendar: Calendar.current,
                                          context: context) {
                switch result {
                case .clock, .laptime, .dateTime, .timestamp, .timecode, .frameCount:
                    // Temporal values have no canonical re-spelling.
                    out.append(line)
                case .number(_, .none, _, _), .variable, .boolean, .error:
                    out.append(canonicalMathText(line))
                case .integer, .variableInt:
                    // r85: base rows keep their EXACT source text
                    // (radix prefixes, bitwise glyphs, underscore
                    // digit runs have no canonical re-spelling).
                    out.append(line)
                case .location, .dms:
                    // r85: coordinate/DMS rows keep their exact text.
                    out.append(line)
                case .money:
                    // A money result that is NOT in natural shape (a
                    // reference to a single-identifier money name like
                    // `rent × 12`): the BOUNDED natural operator pass —
                    // operators canonicalized, every other glyph (names,
                    // markers, prose) byte-identical.
                    out.append(naturalOperatorCanonical(line).text)
                case .number(_, .some, _, _), .date, .blank, .skip, .title, .brokenToken:
                    // Conversions and date lines are preserved
                    // byte-identical: their prose and glyph placement
                    // (unit words, month names) have no caret map.
                    out.append(line)
                }
            } else {
                out.append(line)
            }
        }
        return out.joined(separator: "\n")
    }

    /// True when the line evaluates to a plain number, a variable
    /// assignment, or an evaluation error. Error lines always contain a
    /// digit (the evaluator classifies digit-less lines as prose), so
    /// natural-language text is never classified as mathematical.
    public static func isMathematical(_ line: String,
                                      rates: Rates = Rates(),
                                      decimalPlaces: Int = 7,
                                      context: NumberFormatContext = .legacy) -> Bool {
        let env = TypedEnv()
        return isMathematical(line, env: env, rates: rates, decimalPlaces: decimalPlaces,
                              context: context)
    }

    /// The typed variant: a line is mathematical only when it is NOT in
    /// natural shape (money assignment, rate line, named reference —
    /// preserved byte-identical on every tick) AND it evaluates to a
    /// plain number, a variable assignment, or an evaluation error.
    /// Error lines always contain a digit (the evaluator classifies
    /// digit-less lines as prose), so natural-language text is never
    /// classified as mathematical.
    static func isMathematical(_ line: String, env: TypedEnv,
                               rates: Rates, decimalPlaces: Int,
                               context: NumberFormatContext = .legacy) -> Bool {
        if isNaturalShape(line, env: env) { return false }
        var env2 = env
        switch evalLineTyped(line, env: &env2, rates: rates,
                             decimalPlaces: decimalPlaces,
                             now: Date(), calendar: Calendar.current,
                             context: context) {
        case .number(_, let unit, _, _):
            return unit == nil
        case .clock, .laptime:
            return true
        case .variable, .variableInt, .integer, .boolean, .error:
            return true
        case .location, .dms:
            return false
        case .money, .date, .dateTime, .timestamp, .timecode, .frameCount,
             .blank, .skip, .title, .brokenToken, .none:
            // Money/date/temporal lines keep their exact typed form.
            return false
        }
    }

    /// Pure shape probe for natural lines — no evaluation involved, so
    /// it answers correctly for INCOMPLETE prefixes while typing
    /// (`monthly rent = $`, `food = $50 per`, `contractor = $85 / hr`):
    /// - a currency marker adjacent to a digit anywhere (`$5`, `45$`,
    ///   `$2.5k`);
    /// - an ISO code annotating a number (`100 USD`);
    /// - a grammar-valid natural LHS before `=` — multiword names
    ///   always, single identifiers when the RHS carries a marker;
    /// - a rate or duration word shape (`per day`, `/ hr`, `30 days`);
    /// - a reference to a declared compound name in `env`.
    public static func isNaturalShape(_ line: String, env: TypedEnv) -> Bool {
        if !NaturalCalculation.markerOccurrences(in: line).isEmpty { return true }
        if CurrencyAnnotations.hasAnnotation(in: line) { return true }
        // r82: the shared `=` recognizer — a comparison line
        // (`x == 5`, `flag <= 3`) is never a natural assignment.
        if let split = BooleanLogic.assignmentSplit(line) {
            if let name = NaturalCalculation.naturalLHS(split.lhs) {
                if name.contains(" ") { return true }
                if !NaturalCalculation.markerOccurrences(in: split.rhs).isEmpty { return true }
            }
        }
        let timeWords = "(?:s|sec|secs|second|seconds|min|mins|minute|minutes|"
            + "h|hr|hrs|hour|hours|d|day|days|w|wk|wks|week|weeks)"
        if line.range(of: "(?<![A-Za-z0-9_])per\\s+" + timeWords + "(?![a-z0-9])",
                      options: [.regularExpression, .caseInsensitive]) != nil {
            return true
        }
        if line.range(of: "/\\s*" + timeWords + "(?![a-z0-9])",
                      options: [.regularExpression, .caseInsensitive]) != nil {
            return true
        }
        if line.range(of: "(?<![A-Za-z0-9_])\\d+(?:\\.\\d+)?\\s+" + timeWords + "(?![a-z0-9])",
                      options: [.regularExpression, .caseInsensitive]) != nil {
            return true
        }
        if NamedValues.matches(in: line, env: env).contains(
            where: { !TypedEnv.isLegacyIdentifier($0.display) }) {
            return true
        }
        return false
    }

    /// The pure, BOUNDED operator canonicalizer for natural lines
    /// (money/rate/named/token expressions — see `isNaturalShape`):
    /// - ASCII `*` becomes the canonical `×`;
    /// - binary `+`, `-`, `×`, `÷`, `/`, `^` and `=` get EXACTLY one
    ///   space on each side (unary signs and postfix `%` stay attached);
    /// - every other glyph is preserved verbatim: prose words, currency
    ///   adjacency (`$50`, `45$`, `CA$`), compact suffixes (`2.5k`),
    ///   time/unit words, terminal punctuation, hyphenated words
    ///   (`state-of-the-art`), `and/or`-style prose slashes, leading
    ///   indentation, U+FFFC markers and unrelated explicitly-typed
    ///   whitespace.
    ///
    /// The output keeps every non-space character in order (only `*`
    /// becomes `×`), so the shared `insertionMap` contract applies:
    /// the returned map is monotone and exact for caret/selection and
    /// marker remapping.
    public static func naturalOperatorCanonical(_ line: String, replaceStar: Bool = true) -> (text: String, map: [Int]) {
        naturalOperatorCanonical(line, replaceStar: replaceStar, isDeclared: nil)
    }

    /// `isDeclared` (the input pipeline) additionally preserves the typed
    /// form of signs and slashes that belong to ONE word: exponents,
    /// compound units, hyphenated unit names and zone offsets. nil keeps
    /// the legacy pass exactly.
    static func naturalOperatorCanonical(_ line: String, replaceStar: Bool,
                                         isDeclared: ((String) -> Bool)?)
        -> (text: String, map: [Int]) {
        let ns = line as NSString
        let n = ns.length
        guard n > 0 else { return (line, [0]) }
        let c = (0..<n).map { ns.character(at: $0) }
        let opSet: Set<unichar> = [0x2B, 0x2D, 0x00D7, 0x00F7, 0x2F, 0x5E, 0x3D]
        func isDigit(_ u: unichar) -> Bool { (0x30...0x39).contains(u) }
        func isAlpha(_ u: unichar) -> Bool {
            (0x41...0x5A).contains(u) || (0x61...0x7A).contains(u)
        }
        func isMarker(_ u: unichar) -> Bool {
            u == 0x24 || u == 0x20AC || u == 0x00A3 || u == 0x00A5 || u == 0x20BD
        }
        func prevSig(_ i: Int) -> unichar? {
            var k = i - 1
            while k >= 0, c[k] == 0x20 { k -= 1 }
            return k >= 0 ? c[k] : nil
        }
        func nextSigIndex(_ i: Int) -> Int? {
            var k = i + 1
            while k < n, c[k] == 0x20 { k += 1 }
            return k < n ? k : nil
        }
        /// Whether the operator at `i` is binary (spaced) rather than
        /// unary/prose. Deliberately conservative: a `-` between two
        /// letters is a prose hyphen, a `/` between two letters is prose
        /// (`and/or`) — both pass through byte-identical.
        func binary(_ op: unichar, at i: Int) -> Bool {
            let p = prevSig(i)
            let nx = nextSigIndex(i).flatMap { c[$0] }
            switch op {
            case 0x3D:  // =
                return p != nil
            case 0x2B:  // +
                guard let p else { return false }
                return !opSet.contains(p) && p != 0x28
            case 0x00D7, 0x00F7, 0x5E:  // × ÷ ^
                return p != nil && nx != nil
            case 0x2F:  // /
                guard let p, let nx else { return false }
                // An arithmetic context on EITHER side: `$85 / hr`,
                // `240$ / 2`, `) / (`. Word/word (`and/or`) is prose
                // and passes through byte-identical.
                let pArith = isDigit(p) || p == 0x29 || p == 0x25
                    || p == 0xFFFC || isMarker(p)
                let nxArith = isDigit(nx) || nx == 0x28
                    || nx == 0xFFFC || isMarker(nx)
                return pArith || nxArith
            case 0x2D:  // -
                guard let p, let nx else { return false }
                // After an operator, `=`, `(` or a line start the sign
                // is UNARY: it stays attached to its operand.
                if opSet.contains(p) || p == 0x28 { return false }
                if isDigit(nx) || nx == 0x28 || nx == 0xFFFC || isMarker(nx) { return true }
                if isDigit(p) && isAlpha(nx) { return true }
                return false
            default:
                return false
            }
        }
        var out: [unichar] = []
        out.reserveCapacity(n)
        var i = 0
        while i < n {
            let ch = c[i]
            // `*` is the ASCII multiplication in natural lines: the same
            // binary rule as `×`, emitted as `×`.
            let op: unichar? = (ch == 0x2A) ? 0x00D7 : (opSet.contains(ch) ? ch : nil)
            if let op, binary(op, at: i),
               isDeclared.map({ !belongsToWord(c, at: i, isDeclared: $0) }) ?? true {
                // Left: exactly one space (drop any run, add one).
                while let last = out.last, last == 0x20 { out.removeLast() }
                if !out.isEmpty { out.append(0x20) }
                // `*` emits as `×` only when the replacement is on.
                out.append((ch == 0x2A && !replaceStar) ? 0x2A : op)
                // Right: exactly one space while a next significant
                // glyph exists — EXCEPT before `(`, where the ORIGINAL
                // adjacency is preserved (`× (2)` stays loose, `×(2)`
                // stays tight). Trailing spaces after an operator never
                // survive.
                if let j = nextSigIndex(i) {
                    if c[j] == 0x28 {
                        if i + 1 < n, c[i + 1] == 0x20 {
                            out.append(contentsOf: c[(i + 1)..<j])
                        }
                    } else {
                        out.append(0x20)
                    }
                    i = j
                    continue
                }
                i = n
                continue
            }
            out.append(ch == 0x2A && replaceStar ? 0x00D7 : ch)
            i += 1
        }
        let text = String(utf16CodeUnits: out, count: out.count)
        return (text, insertionMap(from: line, to: text))
    }

    /// The pure text transformation for a mathematical line (see the
    /// type-level rules). Idempotent: already-canonical input comes back
    /// unchanged.
    public static func canonicalMathText(_ input: String, replaceStar: Bool = true) -> String {
        canonicalMathText(input, replaceStar: replaceStar, isDeclared: nil)
    }

    static func canonicalMathText(_ input: String, replaceStar: Bool,
                                  isDeclared: ((String) -> Bool)?) -> String {
        // Preserve leading indentation verbatim.
        var prefix = ""
        var i = input.startIndex
        while i < input.endIndex, input[i] == " " || input[i] == "\t" {
            prefix.append(input[i])
            i = input.index(after: i)
        }
        var s = String(input[i...])
        // Legacy behavior always rewrites `*`; r19 keeps it when the
        // user disabled the replacement (it still gets padded below).
        if replaceStar { s = s.replacingOccurrences(of: "*", with: "×") }
        s = s.replacingOccurrences(of: " {2,}", with: " ", options: .regularExpression)
        s = s.replacingOccurrences(of: "\t", with: " ")
        return prefix + reemit(scan(s, replaceStar: replaceStar, isDeclared: isDeclared),
                               replaceStar: replaceStar)
    }

    /// UTF-16 insertion-point map: `map[p]` is the position in `to` that
    /// corresponds to insertion point `p` (0...`from`'s UTF-16 length)
    /// in `from`. Valid for the formatter's transformations, which keep
    /// every non-space character in the same order (only `*` becomes
    /// `×` and spaces are inserted/removed).
    public static func insertionMap(from: String, to: String) -> [Int] {
        let f = from as NSString
        let t = to as NSString
        var corePosInTo: [Int] = []
        for u in 0..<t.length where !isSpace16(t.character(at: u)) {
            corePosInTo.append(u)
        }
        var prefix = [Int](repeating: 0, count: f.length + 1)
        for u in 0..<f.length {
            prefix[u + 1] = prefix[u] + (isSpace16(f.character(at: u)) ? 0 : 1)
        }
        var map = [Int](repeating: 0, count: f.length + 1)
        for p in 0...f.length {
            let coresBefore = prefix[p]
            if p < f.length, f.character(at: p) == answerTokenMarkerUTF16,
               coresBefore < corePosInTo.count {
                // A linked answer: the position must land ON its marker.
                // A space inserted in front of it (`5+` typed before the
                // token) would otherwise leave the sidecar pointing at
                // that space and the link would be dropped.
                map[p] = corePosInTo[coresBefore]
                continue
            }
            map[p] = coresBefore == 0 ? 0 : corePosInTo[coresBefore - 1] + 1
        }
        return map
    }

    /// Whole-document UTF-16 insertion-point map from `from` to `to`
    /// (both must have the same line count, as produced by
    /// `canonicalDocument`). `map[p]` maps insertion point `p` of the
    /// original document to the canonical one.
    public static func mapDocument(from: String, to: String) -> [Int] {
        let fParts = from.components(separatedBy: "\n")
        let tParts = to.components(separatedBy: "\n")
        var map = [Int]()
        var tOffset = 0
        for (i, line) in fParts.enumerated() {
            let fLineLen = (line as NSString).length
            let tLine = i < tParts.count ? tParts[i] : line
            let lineMap = insertionMap(from: line, to: tLine)
            // The insertion point at the start of line i > 0 is the same
            // point as "just after the previous newline", which the loop
            // already appended — so later lines start at p = 1. Empty
            // later lines contribute no entry of their own.
            let startP = i == 0 ? 0 : 1
            if fLineLen >= startP {
                for p in startP...fLineLen {
                    map.append(tOffset + lineMap[p])
                }
            }
            if i < fParts.count - 1 {
                // The insertion point just after the newline.
                map.append(tOffset + lineMap[lineMap.count - 1] + 1)
            }
            tOffset += (tLine as NSString).length + (i < tParts.count - 1 ? 1 : 0)
        }
        return map
    }

    // MARK: - Scanner

    private struct Tok {
        /// `glue` is a sign or slash that belongs to one word or literal:
        /// it carries no spacing rule of its own.
        enum Kind { case op, unary, parenOpen, parenClose, percent, text, glue }
        let kind: Kind
        let text: String
        let wsBefore: Bool
    }

    /// r82: the comparison/logical glyphs are operators for the
    /// padding rules too; `!` is the prefix negation (it attaches to
    /// its operand like a unary sign), and the two-character forms
    /// `<= >= == != && ||` scan as SINGLE tokens.
    private static let opChars: Set<Character> = ["+", "-", "×", "÷", "/", "^", "=", "<", ">", "!", "&", "|"]
    private static let signChars: Set<Character> = ["+", "-", "×", "÷", "/", "^"]

    private static func scan(_ s: String, replaceStar: Bool,
                             isDeclared: ((String) -> Bool)?) -> [Tok] {
        let units = isDeclared == nil ? [] : Array(s.utf16)
        // With the star replacement OFF, `*` survives the input and must
        // still be treated as a binary operator for the padding rules.
        let ops = replaceStar ? opChars : opChars.union(["*"])
        var toks: [Tok] = []
        var i = s.startIndex
        var wsBefore = false
        while i < s.endIndex {
            let c = s[i]
            if c == " " {
                wsBefore = true
                i = s.index(after: i)
                continue
            }
            let kind: Tok.Kind
            if ops.contains(c) {
                // r82: the two-character boolean operators are one
                // token — `<=` must never be padded to `< =`.
                let j = s.index(after: i)
                if j < s.endIndex {
                    let pair = "\(c)\(s[j])"
                    if pair == "<=" || pair == ">=" || pair == "==" || pair == "!="
                        || pair == "&&" || pair == "||"
                        // The bit shifts: `8 > > 1` is not a shift.
                        || pair == "<<" || pair == ">>" {
                        toks.append(Tok(kind: .op, text: pair, wsBefore: wsBefore))
                        wsBefore = false
                        i = s.index(after: j)
                        continue
                    }
                }
                if let isDeclared,
                   belongsToWord(units, at: s.utf16.distance(from: s.utf16.startIndex, to: i),
                                 isDeclared: isDeclared) {
                    // Part of one word or literal (`1e-3`, `km/h`,
                    // `ton-force`, `UTC+5`, `at -5%`): typed form kept.
                    kind = .glue
                } else if c == "!" {
                    // Logical negation: a prefix glyph that sticks to
                    // its operand, exactly like a unary sign.
                    kind = .unary
                } else if ops.contains(c), signChars.contains(c) || c == "*" {
                    // Sign glyphs are unary when there is nothing
                    // before, or the previous significant token is an
                    // operator/`(`/`=` (`a < -3`, `x = -5`).
                    kind = (toks.isEmpty || lastSignificant(toks)) ? .unary : .op
                } else {
                    // r82: `<` `>` `&` `|` are binary logical operators
                    // — they never take the unary role.
                    kind = .op
                }
            } else if c == "(" {
                kind = .parenOpen
            } else if c == ")" {
                kind = .parenClose
            } else if c == "%" {
                kind = .percent
            } else {
                kind = .text
            }
            var j = i
            if kind == .text {
                while j < s.endIndex,
                      s[j].isLetter || s[j].isNumber || s[j] == "."
                      || s[j] == "_" || s[j] == "," {
                    j = s.index(after: j)
                }
                if j == i { j = s.index(after: i) }
            } else {
                j = s.index(after: i)
            }
            toks.append(Tok(kind: kind, text: String(s[i..<j]), wsBefore: wsBefore))
            wsBefore = false
            i = j
        }
        return toks
    }

    /// Whether the last significant token makes a following sign unary:
    /// an operator, `=`, or `(`.
    private static func lastSignificant(_ toks: [Tok]) -> Bool {
        guard let t = toks.last else { return false }
        switch t.kind {
        case .op, .unary:
            return true
        case .parenOpen:
            return true
        case .parenClose, .percent, .text, .glue:
            return false
        }
    }

    // MARK: - Signs and slashes inside one word

    /// Phrase words after which a sign attached to its operand is unary
    /// (`after 2 years at -5%`): a preposition is never a left operand.
    private static let prepositions: Set<String> = [
        "at", "by", "of", "to", "in", "than", "over", "from",
    ]

    /// Whether the operator glyph at `i` belongs to one word or literal,
    /// so spacing it would change what was typed. Every rule requires the
    /// glyph to be ADJACENT to the word it belongs to, and a word the
    /// sheet declares (`a-1`, `x/2`) always stays an operand:
    /// - an exponent sign: `1e-3`, `1.5E+17` (and the prefix `1e-`);
    /// - a zone offset: `UTC+5`, `GMT-3`;
    /// - a compound unit: `km/h`, `kg/m³`, `L/100km`;
    /// - a hyphenated word: `ton-force`, `light-year`;
    /// - a sign attached to its operand after a preposition: `at -5%`.
    static func belongsToWord(_ c: [unichar], at i: Int,
                              isDeclared: (String) -> Bool) -> Bool {
        let op = c[i]
        guard op == 0x2B || op == 0x2D || op == 0x2F else { return false }
        func digit(_ u: unichar) -> Bool { (0x30...0x39).contains(u) }
        func letter(_ u: unichar) -> Bool {
            UnicodeScalar(u).map { CharacterSet.letters.contains($0) } ?? false
        }
        func wordUnit(_ u: unichar) -> Bool {
            letter(u) || digit(u) || u == 0x5F || u == 0xB2 || u == 0xB3 || u == 0xB0
        }
        guard i > 0 else { return false }
        let next: unichar? = i + 1 < c.count ? c[i + 1] : nil
        if c[i - 1] == 0x20 {
            // `at -5%`: attached on the right, a preposition on the left.
            guard op == 0x2D, let next, next != 0x20 else { return false }
            var end = i - 1
            while end > 0, c[end - 1] == 0x20 { end -= 1 }
            var start = end
            while start > 0, wordUnit(c[start - 1]) { start -= 1 }
            guard start < end else { return false }
            let word = String(utf16CodeUnits: Array(c[start..<end]), count: end - start)
            return prepositions.contains(word.lowercased()) && !isDeclared(word)
        }
        var start = i
        while start > 0, wordUnit(c[start - 1]) { start -= 1 }
        guard start < i else { return false }
        let word = String(utf16CodeUnits: Array(c[start..<i]), count: i - start)
        if op != 0x2F, c[i - 1] == 0x65 || c[i - 1] == 0x45, next.map(digit) ?? true {
            // `1e-`: the run before the `e` is the mantissa digits, and it
            // is not the tail of an identifier.
            let mantissa = c[start..<(i - 1)]
            if !mantissa.isEmpty, mantissa.allSatisfy(digit) { return true }
        }
        guard letter(c[start]), !isDeclared(word) else { return false }
        switch op {
        case 0x2B, 0x2D:
            if word == "UTC" || word == "GMT" { return next.map(digit) ?? true }
            guard op == 0x2D, word.utf16.allSatisfy(letter) else { return false }
            return next.map(letter) ?? true
        default:
            return next != 0x20 && UnitCatalog.resolveToken(word) != nil
        }
    }

    // MARK: - Re-emitter

    private static func reemit(_ toks: [Tok], replaceStar: Bool) -> String {
        // r83: for each token, the last BINARY operator at paren depth
        // 0 before it — the spaced-terminal-`%` conversion (`20/200 %`)
        // is only a conversion when the preceding chain's top level is
        // a division; the space is what distinguishes it from the
        // postfix `20/200%` (percent binds to the last number).
        var lastTopOps: [String?] = []
        lastTopOps.reserveCapacity(toks.count)
        var depth = 0
        var lastTop: String? = nil
        for t in toks {
            lastTopOps.append(lastTop)
            switch t.kind {
            case .parenOpen:
                depth += 1
            case .parenClose:
                if depth > 0 { depth -= 1 }
            case .op:
                if depth == 0 { lastTop = t.text }
            default:
                break
            }
        }
        var out = ""
        var lastWasOp = false
        var justUnary = false
        let hasWordInLine = toks.contains {
            $0.kind == .text && $0.text.contains(where: { $0.isLetter })
        }
        for (idx, t) in toks.enumerated() {
            switch t.kind {
            case .op:
                let glyph = (t.text == "*" && replaceStar) ? "×" : t.text
                if !out.isEmpty && !out.hasSuffix(" ") { out.append(" ") }
                out.append(glyph)
                out.append(" ")
                lastWasOp = true
                justUnary = false
            case .unary:
                // Attached to the operand; a pending space stays only
                // when it belongs to the previous operator (`x × -2`).
                out.append((t.text == "*" && replaceStar) ? "×" : t.text)
                lastWasOp = false
                justUnary = true
            case .parenOpen:
                if t.wsBefore && !out.hasSuffix(" ") { out.append(" ") }
                out.append("(")
                lastWasOp = false
                justUnary = false
            case .parenClose:
                out.append(")")
                lastWasOp = false
                justUnary = false
            case .percent:
                // r83: a TERMINAL ` %` whose preceding chain ends at
                // top level with a division KEEPS its space (`20/200 %`
                // converts the whole division to a percent; `2/3 %`
                // likewise) — the space is semantic and is what keeps
                // the line distinct from the postfix `20/200%` (where
                // the percent binds to the last number). Every other
                // space before `%` (a plain literal `50 %`, a
                // parenthesized primary, a non-terminal `%`) is dropped
                // exactly as before.
                let isLast = idx == toks.count - 1
                // A word anywhere in the line (`1/3 as %`) means this
                // is a phrase, not the spaced division conversion —
                // the space there is ordinary, not semantic.
                let terminalDivision = isLast
                    && t.wsBefore
                    && !hasWordInLine
                    && (lastTopOps[idx] == "/" || lastTopOps[idx] == "÷")
                if terminalDivision {
                    if !out.isEmpty && !out.hasSuffix(" ") { out.append(" ") }
                } else {
                    if !lastWasOp, out.hasSuffix(" ") { out.removeLast() }
                }
                out.append("%")
                lastWasOp = false
                justUnary = false
            case .glue:
                // The typed adjacency on both sides is the meaning.
                if t.wsBefore, !out.isEmpty, !out.hasSuffix(" ") { out.append(" ") }
                out.append(t.text)
                lastWasOp = false
                justUnary = false
            case .text:
                if justUnary {
                    out.append(t.text)
                } else if t.wsBefore && !lastWasOp && !out.hasSuffix("(") {
                    out.append(" ")
                    out.append(t.text)
                } else {
                    out.append(t.text)
                }
                lastWasOp = false
                justUnary = false
            }
        }
        // Trailing whitespace never survives canonicalization.
        if out.hasSuffix(" ") { out.removeLast() }
        return out
    }

    private static func isSpace16(_ u: unichar) -> Bool {
        u == 0x20 || u == 0x09
    }
}
