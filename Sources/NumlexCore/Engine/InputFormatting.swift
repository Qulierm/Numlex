import Foundation

/// Preference-aware input formatting (r19). One pure pass over the
/// typed document returning the transformed text plus the exact
/// document-wide UTF-16 caret map (monotone, one entry per insertion
/// point, newline boundaries stable). Legacy `NotebookFormatting` keeps
/// its pre-r19 behavior for source compatibility; the editor, import and
/// the one-time store migration go through this type with the user's
/// own `InputPreferences`.
///
/// Stages (per line, in order):
///  1. 1:1 glyph substitutions — `*`→`×`, `` ` ``→`+`, digit-bounded
///     p/m/x/d QuickOperators — never change the core order;
///  2. spacing — the bounded natural pass or the math re-emit, only
///     when pad-operators is ON (OFF preserves the typed whitespace);
///  3. thousand grouping — commas inserted into integer parts of digit
///     runs, only for lines that evaluate to a number/variable/money.
public enum InputFormatting {

    // MARK: - Document pass

    public static func formatDocument(
        _ content: String,
        prefs: InputPreferences,
        rates: Rates = Rates(),
        decimalPlaces: Int = 7,
        context: NumberFormatContext = .legacy
    ) -> (text: String, map: [Int]) {
        let lines = content.components(separatedBy: "\n")
        var outLines = [String]()
        outLines.reserveCapacity(lines.count)
        var docMap = [Int]()
        var oldStart = 0
        var newStart = 0
        // The SAME top-down environment advancement as the legacy
        // pass: a natural assignment records its name for LATER lines.
        var env = TypedEnv()
        for line in lines {
            let len = (line as NSString).length
            if let (text, map) = formatLine(line, prefs: prefs, env: &env, rates: rates, decimalPlaces: decimalPlaces, context: context) {
                for p in 0...len { docMap.append(newStart + map[p]) }
                outLines.append(text)
                newStart += (text as NSString).length
            } else {
                for p in 0...len { docMap.append(newStart + p) }
                outLines.append(line)
                newStart += len
            }
            oldStart += len + 1
            newStart += 1
        }
        return (outLines.joined(separator: "\n"), docMap)
    }

    // MARK: - Line pass

    public static func formatLine(
        _ line: String,
        prefs: InputPreferences,
        rates: Rates = Rates(),
        decimalPlaces: Int = 7,
        context: NumberFormatContext = .legacy
    ) -> (text: String, map: [Int])? {
        var env = TypedEnv()
        return formatLine(line, prefs: prefs, env: &env, rates: rates, decimalPlaces: decimalPlaces,
                          context: context)
    }

    /// One line under the given prefs; `env` is the shared top-down
    /// typing environment (advanced exactly like the legacy pass).
    /// Returns nil when the line comes back byte-identical.
    static func formatLine(
        _ line: String,
        prefs: InputPreferences,
        env: inout TypedEnv,
        rates: Rates,
        decimalPlaces: Int,
        context: NumberFormatContext = .legacy
    ) -> (text: String, map: [Int])? {
        guard !line.isEmpty else { return nil }
        // Comments, titles, headings, dividers and tag-only rows are the
        // user's own prose: the evaluator never reads them, so the pass
        // never rewrites them (`// 2026 budget` must stay a title).
        switch SheetLineAnalysis.parse(line).kind {
        case .expression, .totalCommand: break
        case .blank, .heading, .commentTitle, .comment, .divider, .tagOnly: return nil
        }
        guard LineBudget.accepts(line) else { return nil }
        // An ISO date-time is one literal, not a subtraction. It is only
        // recognizable once its `T` arrives, so the spacing and grouping
        // the pass applied to the prefix are undone here.
        if let iso = restoredISODateTime(line, context: context) {
            return iso.text == line ? nil : iso
        }
        let envBefore = env
        let now = Date()
        let calendar = Calendar.current
        // What the sheet would do with the line: the same tag-stripped
        // projection, the same sheet commands (`total last 1000` is a
        // command, `total last 1,000` is not), the same evaluation.
        func meaning(_ text: String) -> Meaning {
            let analysis = SheetLineAnalysis.parse(text)
            let body = analysis.evaluationProjection
            var scratch = envBefore
            return Meaning(
                kind: analysis.kind,
                tags: analysis.tags.map(\.key),
                total: InlineTotal.parse(body, env: envBefore),
                aggregate: SheetAggregateCommand.parse(body, env: envBefore, context: context),
                tagAggregate: TagAggregateLane.parse(analysis)?.kind,
                result: evalLineTyped(body, env: &scratch, rates: rates,
                                      decimalPlaces: decimalPlaces, now: now,
                                      calendar: calendar, context: context))
        }
        // Also records an assignment for the LATER lines (legacy parity).
        let result = evalLineTyped(line, env: &env, rates: rates, decimalPlaces: decimalPlaces,
                                   now: now, calendar: calendar, context: context)
        var kind: PassKind = .none
        var groupable = false
        if NotebookFormatting.isNaturalShape(line, env: envBefore) {
            kind = .natural
            groupable = true
        } else if let result {
                switch result {
                case .number(let v, _, _, _): kind = .math; groupable = v.isFinite
                case .variable: kind = .math; groupable = true
                case .variableInt, .integer:
                    // r85: base rows take the math pass (spacing,
                    // glyph) but are NEVER grouped — radix literal
                    // text is byte-stable through the input pipeline.
                    kind = .math
                case .money(let v, _): kind = .money; groupable = v.isFinite
                case .error: kind = .math
                default: break
                }
        }
        guard kind != .none else { return nil }

        // Stage 1: 1:1 glyph substitutions (core order preserved). The
        // QuickOperators deliberately change the meaning, so everything
        // after this stage is measured against ITS output.
        var chars = Array(line.utf16)
        applyGlyphs(&chars, prefs: prefs)
        let base = String(utf16CodeUnits: chars, count: chars.count)
        // Only a line the pass wants to rewrite pays for the comparison.
        lazy var baseMeaning = meaning(base)
        var text = base
        var map = Array(0...chars.count)

        // Stages 2 and 3 are presentation. Each is applied only when the
        // rewritten line still MEANS the same thing.
        func keepsMeaning(_ candidate: String, regrouped: Bool) -> Bool {
            let changed = meaning(candidate)
            // The spacing pass may complete a line that means nothing yet
            // (it is being typed), but it never turns one proven meaning
            // into another, never breaks a tag, and digits only move in a
            // line that is proven.
            guard changed.tags == baseMeaning.tags else { return false }
            if baseMeaning.isProven {
                guard changed == baseMeaning else { return false }
            } else if regrouped {
                return false
            }
            // The pass runs over the whole document on every keystroke: a
            // result it would rewrite again keeps mutating while the user
            // types somewhere else (`max(1,000,2000)` -> `max(10,002,000)`).
            var again = candidate
            if prefs.padOperators {
                again = spaced(again, kind: kind, prefs: prefs, env: envBefore).text
            }
            if let g = grouped(again, prefs: prefs, context: context, groupable: groupable) {
                again = g.text
            }
            return again == candidate || (!regrouped && strippingGroups(again, context: context)
                == strippingGroups(candidate, context: context))
        }

        // Stage 2: spacing, only when the user wants it.
        if prefs.padOperators {
            let r = spaced(text, kind: kind, prefs: prefs, env: envBefore)
            if r.text != text, keepsMeaning(r.text, regrouped: false) {
                text = r.text
                map = r.map
            }
        }

        // Stage 3: thousand separators on computed lines only. The
        // grouping stage maps ITS input (the text after the spacing
        // pass); compose with the accumulated map.
        if let g = grouped(text, prefs: prefs, context: context, groupable: groupable),
           keepsMeaning(g.text, regrouped: true) {
            map = map.map { g.map[$0] }
            text = g.text
        }

        guard text != line else { return nil }
        return (text, map)
    }

    /// Stage 2 for one line. Names the sheet already declares keep their
    /// operand reading (`a-1`); every other word keeps its own signs.
    private static func spaced(_ text: String, kind: PassKind, prefs: InputPreferences,
                               env: TypedEnv) -> (text: String, map: [Int]) {
        let isDeclared: (String) -> Bool = { env.entry(display: $0) != nil }
        switch kind {
        case .natural, .money:
            return NotebookFormatting.naturalOperatorCanonical(
                text, replaceStar: prefs.replaceAsterisk, isDeclared: isDeclared)
        case .math, .none:
            let canon = NotebookFormatting.canonicalMathText(
                text, replaceStar: prefs.replaceAsterisk, isDeclared: isDeclared)
            return (canon, NotebookFormatting.insertionMap(from: text, to: canon))
        }
    }

    /// Stage 3 for one line (nil when grouping is off or changes nothing).
    private static func grouped(_ text: String, prefs: InputPreferences,
                                context: NumberFormatContext,
                                groupable: Bool) -> (text: String, map: [Int])? {
        let on = context.legacy ? prefs.groupNumbers : context.displayGrouping
        guard on, groupable,
              let (chars, map) = groupDigits(Array(text.utf16), context: context) else { return nil }
        return (String(utf16CodeUnits: chars, count: chars.count), map)
    }

    /// The text without grouping separators: two spellings that differ
    /// only in grouping are the same spacing result.
    private static func strippingGroups(_ text: String, context: NumberFormatContext) -> String {
        let separator = context.groupingSeparator
        return separator.isEmpty ? text : text.replacingOccurrences(of: separator, with: "")
    }

    /// `2,019 - 04 - 01T15:30` (what the pass made of the prefix before
    /// the `T` arrived) back to `2019-04-01T15:30`. Returns the line
    /// itself when it already is the compact literal, nil when the line
    /// does not start with an ISO date-time.
    private static func restoredISODateTime(_ line: String, context: NumberFormatContext)
        -> (text: String, map: [Int])? {
        let c = Array(line.utf16)
        let separators = Set((context.legacy ? [","] : [context.groupingSeparator]
            + context.inputGroupingSeparators).compactMap { $0.utf16.first })
        var keep = [Bool](repeating: true, count: c.count)
        var i = 0
        while i < c.count, c[i] == 0x20 || c[i] == 0x09 { i += 1 }
        func digits(_ n: Int, groupAfterFirst: Bool = false) -> Bool {
            for k in 0..<n {
                if groupAfterFirst, k == 1, i < c.count, separators.contains(c[i]) {
                    keep[i] = false
                    i += 1
                }
                guard i < c.count, isDigit16(c[i]) else { return false }
                i += 1
            }
            return true
        }
        func dash() -> Bool {
            if i < c.count, c[i] == 0x20 { keep[i] = false; i += 1 }
            guard i < c.count, c[i] == 0x2D else { return false }
            i += 1
            if i < c.count, c[i] == 0x20 { keep[i] = false; i += 1 }
            return true
        }
        guard digits(4, groupAfterFirst: true), dash(), digits(2), dash(), digits(2),
              i < c.count, c[i] == 0x54 || c[i] == 0x74 else { return nil }
        if i + 1 < c.count, !isDigit16(c[i + 1]) { return nil }
        var out: [unichar] = []
        var map = [0]
        for (k, unit) in c.enumerated() {
            if keep[k] { out.append(unit) }
            map.append(out.count)
        }
        return (String(utf16CodeUnits: out, count: out.count), map)
    }

    private enum PassKind { case none, natural, math, money }

    /// Everything the sheet reads from one line.
    private struct Meaning: Equatable {
        let kind: SheetLineKind
        let tags: [String]
        let total: InlineTotalCommand?
        let aggregate: SheetAggregateCommand?
        let tagAggregate: TagAggregateKind?
        let result: LineResult?

        var isProven: Bool {
            if total != nil || aggregate != nil || tagAggregate != nil { return true }
            switch result {
            case .none, .skip, .error: return false
            default: return true
            }
        }
    }

    // MARK: - Stage 1: glyph substitutions (1:1)

    static func applyGlyphs(_ c: inout [unichar], prefs: InputPreferences) {
        if prefs.replaceAsterisk {
            for i in c.indices where c[i] == 0x2A { c[i] = 0x00D7 }  // * -> ×
        }
        if prefs.replaceBacktick {
            for i in c.indices where c[i] == 0x60 { c[i] = 0x2B }    // ` -> +
        }
        if prefs.quickOperators {
            for i in c.indices {
                let ch = c[i]
                guard ch == 0x70 || ch == 0x6D || ch == 0x78 || ch == 0x64 else { continue }
                guard i > 0, i + 1 < c.count else { continue }
                let l = c[i - 1], r = c[i + 1]
                // r85: `x` inside a radix literal (`0x1F`) must never
                // become ×. A `0` immediately before the x is a
                // literal prefix when it is NOT itself part of a
                // longer digit run (`10x5` is a true multiply: the
                // `0` sits after a `1`).
                if ch == 0x78 {
                    if l == 0x78 || l == 0x58 { continue }
                    if l == 0x30 {
                        if i >= 2 {
                            let b = c[i - 2]
                            if (0x30...0x39).contains(b) { /* digit run: real multiply */ }
                            else { continue }  // `0x` prefix at/after a boundary
                        } else {
                            continue  // line starts `0x`
                        }
                    }
                    let isDigit = { (v: unichar) in (0x30...0x39).contains(v) }
                    guard isDigit(l) || isDigit(r) else { continue }
                }
                guard l >= 0x30, l <= 0x39, r >= 0x30, r <= 0x39 else { continue }
                // Digit-bounded completion: the left digit must not be
                // part of an identifier (`a5m3`, `x12p4y` stay
                // untouched) — walk left across the whole digit run.
                var d = i - 1
                while d >= 0, isDigit16(c[d]) { d -= 1 }
                if d >= 0, isIdentChar16(c[d]) { continue }
                switch ch {
                case 0x70: c[i] = 0x2B     // p -> +
                case 0x6D: c[i] = 0x2D     // m -> -
                case 0x78: c[i] = 0x00D7   // x -> ×
                case 0x64: c[i] = 0x00F7   // d -> ÷
                default: break
                }
            }
        }
    }

    static func isDigit16(_ u: unichar) -> Bool { u >= 0x30 && u <= 0x39 }
    static func isIdentChar16(_ u: unichar) -> Bool {
        (u >= 0x41 && u <= 0x5A) || (u >= 0x61 && u <= 0x7A) || u == 0x5F
    }

    // MARK: - Stage 3: thousand grouping

    /// Groups the integer parts of digit runs with commas and returns
    /// the line map for the WHOLE grouping stage (pre-grouping line
    /// positions -> grouped line positions). Returns nil when nothing
    /// changes.
    ///
    /// Skipped: identifier tails (`x1234`), fractional parts (a run
    /// right after `.`), exponent digits (a run right after `e`/`E`),
    /// runs shorter than four integer digits. In-progress grouped
    /// tokens are merged and regrouped, so `1,0000` normalizes to
    /// `10,000`; a digit run after a comma whose merge is ambiguous
    /// stays byte-identical.
    /// r73: context-aware grouping. Legacy inserts `,`; regional
    /// contexts insert their own separator (Western `12.345`,
    /// Eastern `12\u{00A0}345`, the system locale's separator) and
    /// merge in-progress chains across that same separator set — the
    /// documented `1,0000 -> 10,000` behavior generalized. Returns
    /// nil when grouping is off for the context (legacy gates on
    /// `prefs.groupNumbers`, regional on its display toggle), when
    /// the context carries no grouping separator, or when nothing
    /// changes.
    static func groupDigits(_ c: [unichar],
                            context: NumberFormatContext) -> (chars: [unichar], map: [Int])? {
        // The inserted separator (the context's grouping separator's
        // first code unit; BMP-only in every preset and system
        // locale in practice).
        let insSep: unichar
        let mergeSet: Set<unichar>
        let decimalGuard: unichar
        if context.legacy {
            insSep = 0x2C
            mergeSet = [0x2C]
            decimalGuard = 0x2E
        } else {
            guard let first = context.groupingSeparator.unicodeScalars.first else { return nil }
            guard first.value <= 0xFFFF else { return nil } // > UTF-16 unit: no inline grouping
            insSep = unichar(first.value)
            var m: Set<unichar> = [insSep]
            for extra in context.inputGroupingSeparators {
                guard let f = extra.unicodeScalars.first, f.value <= 0xFFFF else { continue }
                m.insert(unichar(f.value))
            }
            mergeSet = m
            decimalGuard = context.decimalComma ? 0x2C : 0x2E
        }
        let n = c.count
        // Inside a call whose arguments are separated by the very glyph
        // that groups digits, a typed separator is ALWAYS an argument
        // boundary: `max(1000,2000)` has two arguments, and neither
        // inserting nor merging groups there can keep that readable.
        let callDepth: [Int] = {
            guard context.argumentSeparator.utf16.first == insSep else { return [] }
            let line = String(utf16CodeUnits: c, count: c.count)
            let depth = FunctionCalls.context(line).depth
            return zip(line, depth).flatMap { ch, d in Array(repeating: d, count: ch.utf16.count) }
        }()
        func insideCall(_ k: Int) -> Bool { callDepth.indices.contains(k) && callDepth[k] > 0 }
        // Detect the edit regions: each replaces a pre range with a
        // regrouped digit string (same digits, new comma placement).
        struct Edit { var start: Int; var end: Int; var post: [unichar] }
        var edits: [Edit] = []
        var i = 0
        while i < n {
            if !isDigit16(c[i]) { i += 1; continue }
            let a = i
            while i < n, isDigit16(c[i]) { i += 1 }
            let b = i
            if insideCall(a) { continue }
            let prev = a > 0 ? c[a - 1] : 0
            // Identifier/exponent/fraction guards apply to the run itself.
            if isIdentChar16(prev) || prev == 0x65 || prev == 0x45 || prev == decimalGuard { continue }
            // Merge a preceding grouped prefix when well-formed
            // (`1,0000` / `1.0000` / `1 0000` in progress, per the
            // context's separator set). An invalid merge leaves the
            /// run untouched (it belongs to an ambiguous group).
            var sStart = a
            if mergeSet.contains(prev) {
                var k = a - 1
                while k > 0, isDigit16(c[k - 1]) || mergeSet.contains(c[k - 1]) { k -= 1 }
                if k < a - 1, isDigit16(c[k]) {
                    var valid = true
                    var j = k
                    while j < b {
                        if mergeSet.contains(c[j]) {
                            // Digits on both sides; at most four after
                            // (three + the one in progress).
                            guard isDigit16(c[j - 1]), isDigit16(c[j + 1]) else { valid = false; break }
                            var after = 0
                            var t = j + 1
                            while t < b, isDigit16(c[t]) { after += 1; t += 1 }
                            if after > 4 { valid = false; break }
                        }
                        j += 1
                    }
                    let before = k > 0 ? c[k - 1] : 0
                    if valid, !isIdentChar16(before), before != decimalGuard, before != 0x65, before != 0x45 {
                        sStart = k
                    } else {
                        continue  // ambiguous: leave the run byte-identical
                    }
                } else {
                    continue
                }
            }
            let seg = Array(c[sStart..<b])
            let digitsOnly = seg.filter { isDigit16($0) }
            let intLen = digitsOnly.count
            guard intLen >= 4 else { continue }
            var post = [unichar]()
            post.reserveCapacity(intLen + intLen / 3)
            var written = 0
            for d in digitsOnly {
                post.append(d)
                written += 1
                if written < intLen, (intLen - written) % 3 == 0 { post.append(insSep) }
            }
            if post.count != seg.count || post != seg {
                edits.append(Edit(start: sStart, end: b, post: post))
            }
        }
        guard !edits.isEmpty else { return nil }
        // Build the grouped line + the exact map (pre positions 0...n).
        var out = [unichar]()
        out.reserveCapacity(n + 8)
        var map = [Int](repeating: 0, count: n + 1)
        var pre = 0
        var postPos = 0
        var ei = 0
        while pre <= n {
            if ei < edits.count, edits[ei].start == pre {
                let e = edits[ei]
                let segPre = Array(c[e.start..<e.end])
                let digitCount = e.post.filter { isDigit16($0) }.count
                // qEnd[k] = the offset in `post` after the k-th digit,
                // including any commas placed right after it.
                var qEnd = [Int](repeating: 0, count: digitCount + 1)
                var k = 0
                var p = 0
                for ch in e.post {
                    if isDigit16(ch) {
                        k += 1
                        p += 1
                        qEnd[k] = p
                    } else {
                        p += 1
                        if k > 0 { qEnd[k] = p }
                    }
                }
                for t in 0...segPre.count {
                    var kk = 0
                    for ch in segPre.prefix(t) where isDigit16(ch) { kk += 1 }
                    map[e.start + t] = postPos + qEnd[kk]
                }
                out.append(contentsOf: e.post)
                postPos += e.post.count
                pre = e.end
                ei += 1
            } else if pre < n {
                map[pre] = postPos
                out.append(c[pre])
                postPos += 1
                pre += 1
            } else {
                map[pre] = postPos
                break
            }
        }
        return (out, map)
    }
}
