import Foundation

func normalizeExprCorrect(_ expr: String) -> String {
    normalizeExprCorrect(expr, context: .legacy)
}

/// r73: the context-aware normalization.
///
/// - decimal-point modes (legacy, North America, dot-decimal system
///   locales): the EXACT r47 function-aware comma rule, unchanged —
///   outside a call every comma is stripped (`1,234` -> `1234`);
///   inside a call a comma stays an argument separator unless it is a
///   grouping comma by the shared `FunctionCalls` rule.
/// - decimal-comma modes (Western/Eastern Europe, comma-decimal system
///   locales): a comma directly after a digit is the DECIMAL separator
///   and becomes `.` (`1,5` -> `1.5`; a stray comma stays and the
///   tokenizer reports it — deterministic, no silent rewrite); the
///   context's grouping separator (`.`, NBSP — plus the Eastern
///   preset's plain space) is stripped ONLY in well-formed groups:
///   a 1-3 digit run before and EXACTLY three digits after (the
///   following character must not be a digit, so `1.2345` keeps its
///   decimal meaning and `1.23` reads as the decimal 1.23);
/// - both: the k/m expansion below runs after all of the above.
public func normalizeExprCorrect(_ expr: String, context: NumberFormatContext) -> String {
    let chars = Array(expr)
    let n = chars.count
    // r47's function-aware depth map. Decimal-comma modes still need
    // it: a spaced comma decimal OUTSIDE a call (`1, 5 + 1` -> `1.5`)
    // converts, while the same shape INSIDE a call stays an argument
    // separator (`sum(1, 5)`).
    let fnCtx = FunctionCalls.context(expr)
    // The grouping separators this mode strips (dot modes group with
    // `,` which never reaches the stripping path — it IS the decimal
    // mode's stripped/kept character above).
    let groupChars: Set<Character> = {
        var set: Set<Character> = []
        func add(_ str: String) {
            str.unicodeScalars.forEach { set.insert(Character($0)) }
        }
        if !context.legacy {
            add(context.groupingSeparator)
            context.inputGroupingSeparators.forEach(add)
        }
        return set
    }()
    func isDig(_ i: Int) -> Bool { i >= 0 && i < n && chars[i].isNumber }
    func isWord(_ c: Character) -> Bool { c.isLetter || c == "_" }
    func isWellFormedGroup(_ i: Int) -> Bool {
        guard i > 0, isDig(i - 1) else { return false }
        var runStart = i - 1
        while runStart - 1 >= 0, isDig(runStart - 1) { runStart -= 1 }
        let runLen = i - runStart
        guard (1...3).contains(runLen) else { return false }
        // Identifier guard: `a 234` must not fuse into an identifier.
        if runStart - 1 >= 0, isWord(chars[runStart - 1]) { return false }
        for k in 1...3 {
            if i + k >= n || !isDig(i + k) { return false }
        }
        if i + 4 < n, isDig(i + 4) { return false } // >= 4 digits after: decimal-ish, keep
        return true
    }
    var out: [Character] = []
    out.reserveCapacity(chars.count)
    // r73: set when a spaced comma decimal just became `.` and the
    // space that separated comma and digit must be dropped for the
    // decimal to stay well-formed (`1, 5` -> `1.5`, never `1. 5`).
    var commaDecimalEatsSpace = false
    for (i, ch) in chars.enumerated() {
        if commaDecimalEatsSpace, ch == " " {
            commaDecimalEatsSpace = false
            continue
        }
        commaDecimalEatsSpace = false
        if ch == "," {
            if context.decimalComma {
                if i > 0, isDig(i - 1) {
                    // A digit-adjacent comma is the decimal separator
                    // at any depth (`sum(1,5)` keeps working). A
                    // SPACED comma decimal converts only OUTSIDE a
                    // call — `1, 5 + 1` -> `1.5 + 1` — while the same
                    // shape inside a call stays an argument separator
                    // (`sum(1, 5)`).
                    let nextDigit = i + 1 < n && isDig(i + 1)
                    if nextDigit {
                        out.append(".")
                    } else if fnCtx.depth[i] == 0 {
                        out.append(".")
                        commaDecimalEatsSpace = true
                    } else {
                        out.append(ch)
                    }
                } else {
                    out.append(ch) // stray: the tokenizer reports it
                }
                continue
            }
            if fnCtx.depth[i] > 0,
               !FunctionCalls.isGroupingComma(chars, at: i) {
                out.append(ch)
            }
            continue
        }
        if groupChars.contains(ch), isWellFormedGroup(i) {
            continue // strip the well-formed group separator
        }
        out.append(ch)
    }
    var s = String(out)
    func expand(_ input: String, suffix: String, mult: String) -> String {
        guard input.utf16.contains(where: { $0 | 0x20 == suffix.utf16.first || $0 == 0x212A }),
              let regex = compactSuffixPatterns[suffix] else { return input }
        let ns = input as NSString
        var result = input
        let matches = regex.matches(in: input, range: NSRange(location: 0, length: ns.length)).reversed()
        for m in matches {
            let num = ns.substring(with: m.range(at: 1))
            let repl = "(\(num)*\(mult))"
            if let r = Range(m.range, in: result) { result.replaceSubrange(r, with: repl) }
        }
        return result
    }
    s = expand(s, suffix: "k", mult: "1000")
    s = expand(s, suffix: "m", mult: "1000000")
    return s
}

// Compiled once: these run for every line on every keystroke.
private let compactSuffixPatterns: [String: NSRegularExpression] = {
    var patterns: [String: NSRegularExpression] = [:]
    for suffix in ["k", "m"] {
        patterns[suffix] = try? NSRegularExpression(
            pattern: "(\\d+(?:\\.\\d+)?)\\s*\(suffix)\\b", options: .caseInsensitive)
    }
    return patterns
}()
private let identifierPattern = try? NSRegularExpression(pattern: #"^[A-Za-z_]\w*$"#)
private let assignmentPattern = try? NSRegularExpression(pattern: #"^\s*([A-Za-z_]\w*)\s*="#)
private let wordPattern = try? NSRegularExpression(pattern: #"[A-Za-z_]\w*"#)

func isValidIdentifier(_ name: String) -> Bool {
    guard let regex = identifierPattern else { return false }
    if regex.firstMatch(in: name, range: NSRange(name.startIndex..., in: name)) != nil { return true }
    // One word of any other alphabet (`цена`) declares just the same.
    return !name.contains(where: \.isWhitespace) && NaturalCalculation.naturalLHS(name) != nil
}

/// r83: the typed variable table for the kind-aware engines: every
/// finite scalar carries its semantic kind (percent/multiplier
/// propagate contextually), booleans their real value; money entries
/// are ABSENT (they fail the residual guard and error safely, exactly
/// like the legacy `[String: Double]` projection).
func typedTable(_ env: TypedEnv) -> [String: TypedScalar] {
    var t: [String: TypedScalar] = [:]
    for e in env.entries {
        switch e.qty {
        case .scalar(let v, let k, _) where v.isFinite:
            t[e.display] = .number(value: v, kind: k)
        case .bool(let b):
            t[e.display] = .bool(b)
        default:
            break
        }
    }
    return t
}

private func tryEvaluateCleaned(_ line: String, variables: [String: Double],
                             context: NumberFormatContext = .legacy) -> Double? {
    guard !MeaningfulWords.present(in: line, variables: variables) else { return nil }
    // Replace unknown words with empty
    var cleaned = line
    if let regex = wordPattern {
        let ns = line as NSString
        let matches = regex.matches(in: line, range: NSRange(location: 0, length: ns.length)).reversed()
        for m in matches {
            let w = ns.substring(with: m.range)
            if variables[w] == nil {
                if let r = Range(m.range, in: cleaned) { cleaned.replaceSubrange(r, with: "") }
            }
        }
    }
    let trimmed = cleaned.trimmingCharacters(in: .whitespaces)
    if trimmed.isEmpty { return nil }
    // if only operators/parens/space and no digit -> skip
    if trimmed.range(of: #"\d"#, options: .regularExpression) == nil {
        // check if it contains only allowed chars without digit
        if trimmed.range(of: #"^[\s+\-*/^%().×]*$"#, options: .regularExpression) != nil { return nil }
    }
    do {
        return try evaluateExpression(trimmed, variables: variables, context: context)
    } catch { return nil }
}

/// The assignment LHS name of a line: a natural multiword LHS when
/// that grammar accepts it, otherwise the legacy single identifier.
/// r82: the `=` is recognized through `BooleanLogic.assignmentSplit`
/// (the single shared recognizer — `==`, `!=`, `<=`, `>=` never enter
/// assignment routes).
func assignmentLHSName(_ line: String) -> String? {
    guard let split = BooleanLogic.assignmentSplit(line) else { return nil }
    let lhs = split.lhs
    if let natural = NaturalCalculation.naturalLHS(lhs) {
        return natural
    }
    let trimmed = lhs.trimmingCharacters(in: .whitespaces)
    return isValidIdentifier(trimmed) ? trimmed : nil
}

private func evalAssignment(line: String, env: inout TypedEnv, decimalPlaces: Int,
                                   context: NumberFormatContext = .legacy,
                                   random: RandomEvaluationContext? = nil) -> LineResult? {
    guard let split = BooleanLogic.assignmentSplit(line) else { return nil }
    let left = split.lhs.trimmingCharacters(in: .whitespaces)
    let rightRaw = split.rhs.trimmingCharacters(in: .whitespaces)
    let right = normalizeExprCorrect(rightRaw, context: context)
    if !isValidIdentifier(left) { return .error(message: "Invalid assignment") }
    // r33: global constants are IMMUTABLE in a sheet.
    if env.isConstant(display: left) {
        return .error(message: "Cannot assign to constant")
    }
    if right.isEmpty { return .error(message: "Missing expression") }
    // r85: an exact integer right-hand side (radix literal, bitwise
    // expression, base converter) is recorded as the full Int64.
    if IntegerLane.hasStrongTrigger(rightRaw, env: env)
        || IntegerLane.hasWeakTrigger(rightRaw, env: env),
       let ir = IntegerLane.tryLine(right, env: env, context: context, decimalPlaces: decimalPlaces),
       case .integer(let v, let radix) = ir {
        env.set(display: left, qty: .integer(value: v, radix: radix))
        return .variableInt(name: left, value: v, radix: radix)
    }
    do {
        // r83: the kind-aware engine — a percent/multiplier right-hand
        // side (`x = 10% + 20%`, `x = 1.5x`) records its semantic kind
        // in the environment and the displayed answer.
        let (raw, kind) = try evaluateExpressionKinded(right, variables: typedTable(env), context: context, random: random)
        let v = roundResult(raw, decimalPlaces: decimalPlaces)
        env.set(display: left, qty: .scalar(value: v, kind: kind, fraction: nil))
        return .variable(name: left, value: v, kind: kind, fraction: nil)
    } catch {
        // r47: a function-shaped RHS is STRICT — it never degrades to a
        // word-stripped parenthesized operand (no `(9)` from `sqr(9)`)
        // and the environment is left untouched. The route already
        // surfaces LocalizedError messages, so the precise syntax/domain
        // failure stays visible here.
        if FunctionCalls.hasCallHead(rightRaw) {
            return .error(message: (error as? LocalizedError)?.errorDescription ?? "Invalid expression")
        }
        if let cleaned = tryEvaluateCleaned(right, variables: env.scalarDict(), context: context) {
            let v = roundResult(cleaned, decimalPlaces: decimalPlaces)
            env.set(display: left, qty: .scalar(v))
            return .variable(name: left, value: v)
        }
        return .error(message: (error as? LocalizedError)?.errorDescription ?? "\(error)")
    }
}

private func evalFreeExpression(line: String, variables: [String: TypedScalar], decimalPlaces: Int,
                                         context: NumberFormatContext = .legacy,
                                         random: RandomEvaluationContext? = nil) -> LineResult? {
    let trimmed = normalizeExprCorrect(line.trimmingCharacters(in: .whitespaces), context: context)
    if trimmed.isEmpty { return nil }
    if trimmed.range(of: #"\d"#, options: .regularExpression) == nil {
        // Without a digit only names the sheet declares make a line math
        // (`price`, `price × qty`): one unknown word and it is prose.
        guard let tokens = try? tokenize(trimmed, context: context),
              tokens.contains(where: {
                  if case .identifier(let n) = $0 { return variables[n] != nil } else { return false }
              }),
              tokens.allSatisfy({
                  guard case .identifier(let n) = $0 else { return true }
                  return variables[n] != nil || MathFunctions.isKnown(n)
              }) else { return nil }
        // `price qty` and `a -` name values but compute nothing.
        guard let (raw, kind) = try? evaluateExpressionKinded(
            trimmed, variables: variables, context: context, random: random) else { return nil }
        return .number(value: roundResult(raw, decimalPlaces: decimalPlaces),
                       unit: nil, kind: kind, fraction: nil)
    }
    do {
        // r83: kind-aware — a percent mode (`10% + 20%` = 30%) or a
        // multiplier literal (`1.5x`) keeps its semantic kind on the
        // result; the plain projection keeps the legacy value.
        let (raw, kind) = try evaluateExpressionKinded(trimmed, variables: variables,
                                                       context: context, random: random)
        return .number(value: roundResult(raw, decimalPlaces: decimalPlaces),
                       unit: nil, kind: kind, fraction: nil)
    } catch {
        // r47: a function-shaped line is STRICT on the free-expression
        // route too: unknown, malformed or domain-failing calls never
        // fall back to a word-stripped parenthesized operand and never
        // mutate the environment. The free-line presentation stays the
        // generic message (the precise failure is visible on the
        // assignment route, which surfaces LocalizedError).
        if FunctionCalls.hasCallHead(line) {
            return .error(message: "Invalid expression")
        }
        let doubles = variables.compactMapValues { entry in
            if case .number(let v, _) = entry, v.isFinite { return v } else { return nil }
        }
        if let cleaned = tryEvaluateCleaned(trimmed, variables: doubles, context: context) {
            return .number(value: roundResult(cleaned, decimalPlaces: decimalPlaces), unit: nil)
        }
        return .error(message: "Invalid expression")
    }
}

// MARK: - Typed named-value expressions

/// The SHARED strict core for named expressions (r33): every compound
/// (multiword) name occurrence is substituted with a tokenizer
/// placeholder, the residual text must contain nothing but numbers,
/// operators, parentheses, `of` and placeholders (NO word stripping, NO
/// fallback), and the shared expression engine evaluates the result.
/// Returns the FULL-precision value plus the set of money codes the
/// referenced names carry (more than one ⇒ hidden error upstream).
/// No rounding happens here — display rounding is the caller's choice.
func namedExprCore(_ line: String, env: TypedEnv,
                   context: NumberFormatContext = .legacy,
                   random: RandomEvaluationContext? = nil) -> (value: Double, codes: Set<String>)? {
    strictExprCore(line, env: env, extraVars: [:], context: context, random: random)
}

/// The SHARED strict named-expression core with OPTIONAL extra scalar
/// variables (r47: the unitless token route feeds its marker
/// placeholders through here, so function semantics are never
/// duplicated outside the one shared engine). `extraVars` win over env
/// entries on key collision (the placeholders are collision-proof).
func strictExprCore(_ line: String,
                    env: TypedEnv,
                    extraVars: [String: Double],
                    context: NumberFormatContext = .legacy,
                    random: RandomEvaluationContext? = nil) -> (value: Double, codes: Set<String>)? {
    let matches = NamedValues.matches(in: line, env: env)
    var expr = line
    var vars: [String: Double] = [:]
    vars.merge(extraVars) { _, new in new }
    var codes: Set<String> = []
    for e in env.entries {
        switch e.qty {
        case .scalar(let v, _, _) where v.isFinite:
            vars[e.display] = v
        case .money(let v, _) where v.isFinite:
            vars[e.display] = v
        default:
            break
        }
    }
    for (idx, m) in matches.enumerated() {
        switch m.entry.qty {
        case .scalar(let v, _, _) where v.isFinite:
            vars[namePlaceholder(idx)] = v
        case .money(let v, let c) where v.isFinite:
            vars[namePlaceholder(idx)] = v
            codes.insert(c.uppercased())
        default:
            break
        }
    }
    guard codes.count <= 1 else { return nil }
    // r47: a function call NEVER carries money — a same-currency named
    // money argument would otherwise silently keep its currency through
    // sqrt/log/.... Hidden generic error, nothing is stripped.
    if FunctionCalls.hasCallHead(line), !codes.isEmpty {
        return nil
    }
    for (idx, m) in matches.enumerated().reversed() {
        expr = (expr as NSString).replacingCharacters(in: m.range,
                                                      with: namePlaceholder(idx))
    }
    let trimmed = expr.trimmingCharacters(in: .whitespaces)
    guard !trimmed.isEmpty else { return nil }
    do {
        let normalized = normalizeExprCorrect(trimmed, context: context)
        // Residual guard: every identifier must be a placeholder (or a
        // value the environment knows), the `of` infix, or a KNOWN
        // builtin in call position — a builtin call head is grammar,
        // never an unknown word, while its arguments stay guarded.
        for t in try tokenize(normalized, context: context) {
            if case .identifier(let n) = t,
               n != "of", vars[n] == nil, !MathFunctions.isKnown(n) {
                return nil
            }
        }
        let raw = try evaluateExpression(normalized, variables: vars, context: context, random: random)
        guard raw.isFinite else { return nil }
        return (raw, codes)
    } catch {
        return nil
    }
}

/// Evaluates an expression that may reference DECLARED named values,
/// with the line-pipeline's display rounding (10 decimals) applied.
func evaluateNamedExpr(_ line: String, env: TypedEnv,
                        context: NumberFormatContext = .legacy,
                        random: RandomEvaluationContext? = nil) -> (value: Double, codes: Set<String>)? {
    guard let r = namedExprCore(line, env: env, context: context, random: random) else { return nil }
    return (roundResult(r.value, decimalPlaces: 10), r.codes)
}

/// `<name> to|in <unit>` conversion shape: the line starts with ONE
/// declared name, then exactly one `to`/`in` keyword and a non-empty
/// unit expression. Returns the unit text, or nil.
private func namedConversionShape(line: String, env: TypedEnv) -> String? {
    let ns = line as NSString
    let matches = NamedValues.matches(in: line, env: env)
    guard matches.count == 1 else { return nil }
    var offset = 0
    while offset < ns.length, ns.character(at: offset) == 0x20 { offset += 1 }
    guard matches[0].range.location == offset else { return nil }
    let after = ns.substring(from: NSMaxRange(matches[0].range))
    let t = after.trimmingCharacters(in: .whitespaces)
    let lower = t.lowercased()
    guard lower.hasPrefix("to") || lower.hasPrefix("in") else { return nil }
    guard t.count > 2, t.dropFirst(2).first!.isWhitespace else { return nil }
    let unitText = t.dropFirst(2).trimmingCharacters(in: .whitespaces)
    guard !unitText.isEmpty, unitText.contains(where: { $0.isLetter }) else { return nil }
    return unitText
}

/// The typed named-value pipeline stage: runs ONLY for lines that
/// reference a declared compound name (single-identifier lines keep the
/// legacy paths byte-for-byte). A line referencing a declared compound
/// name NEVER falls through to the word-stripping fallback — anything
/// it cannot evaluate is a hidden generic error.
private func evalNamedLine(_ line: String,
                           env: inout TypedEnv,
                           rates: Rates,
                           decimalPlaces: Int,
                   context: NumberFormatContext = .legacy,
                   random: RandomEvaluationContext? = nil) -> LineResult? {
    // 1. Explicit conversion of a named quantity: `monthly rent in EUR`.
    if let unit = namedConversionShape(line: line, env: env) {
        let matches = NamedValues.matches(in: line, env: env)
        switch matches[0].entry.qty {
        case .money(let v, let code):
            guard let from = UnitCatalog.resolveExpression(code) else {
                return .error(message: "Invalid conversion")
            }
            guard let to = UnitCatalog.resolveExpression(unit) else {
                return .error(message: "Unknown units")
            }
            if case .currency = to.unit.kind {
                guard let r = rates.rate(from: code, to: to.unit.label) else {
                    return .error(message: "Rates unavailable")
                }
                let value = v * r
                guard value.isFinite else { return .error(message: "Invalid conversion") }
                return .number(value: roundResult(value, decimalPlaces: max(decimalPlaces, 10)),
                               unit: to.unit.label)
            }
            return .error(message: "Invalid conversion")
        case .scalar, .bool, .quantity, .integer:
            break  // unitless/boolean/quantity/integer name: not convertible here
        }
    }
    // 2. Named reference expression: `monthly rent × 12`,
    //    `monthly rent + phone bill`, `monthly rent + 5%`.
    if let (v, codes) = evaluateNamedExpr(line, env: env, context: context, random: random) {
        if let c = codes.first {
            return .money(value: v, code: c)
        }
        return .number(value: v, unit: nil)
    }
    // r53: the strict core above rejects bounded neutral prose (a line
    // like `5 people × apple` after `apple = 5$`), so before failing,
    // hand the line to the natural money core: the currency comes from
    // an explicit marker/ISO or from a referenced typed money name. A
    // line that is neither strict nor natural (unknown prose, mixed
    // currencies, function calls on money) stays a hidden generic
    // error — no word-stripping fallback is introduced.
    switch NaturalCalculation.moneyOutcome(line, env: env, context: context,
                                           rates: rates) {
    case .money(let v, let c):
        return .money(value: v, code: c)
    case .ratesUnavailable:
        return .error(message: "Rates unavailable")
    case .malformed, .none:
        break
    }
    // r82: a boolean line that references a declared name (a compound
    // boolean name, or a single-identifier boolean variable) is
    // finished by the strict boolean core — money/scalar routes above
    // never see it, and a boolean line never degrades to the generic
    // numeric fallback.
    switch BooleanLogic.boolOutcome(line, env: env, context: context) {
    case .value(let b):
        return .boolean(value: b)
    case .error(let m):
        return .error(message: m)
    case .notBool:
        break
    }
    return .error(message: "Invalid expression")
}

// MARK: - Weather lines (r55)

/// Resolves a strict `weather in <place>` query against the pure
/// weather context (no network, no mutation): a ready snapshot
/// becomes an ordinary temperature number (`C°`, full precision up to
/// 10 decimals like conversions); loading stays quiet (`.skip`, never
/// a false error); a terminal failure with no cache is the stable
/// `Weather unavailable` sentinel the view localizes at render time.
private func evalWeatherLine(_ query: WeatherQuery,
                              weather: WeatherContext,
                              decimalPlaces: Int) -> LineResult {
    switch weather.lookup(query) {
    case .ready(let snap):
        // The requested metric of the place's ONE snapshot (current /
        // daily high / daily low / apparent). A snapshot that does not
        // carry it is not `isValid`, so this cannot happen for a ready
        // lookup — the guard keeps the contract explicit anyway.
        guard let value = snap.celsius(for: query.kind) else { return .skip }
        return .number(value: roundResult(value,
                                          decimalPlaces: max(decimalPlaces, 10)),
                       unit: WeatherQuery.celsiusUnitLabel)
    case .loading:
        return .skip
    case .unavailable:
        return .error(message: WeatherQuery.unavailableMessage)
    }
}

// MARK: - The shared line pipeline

/// The full line pipeline in strict order, over the SHARED typed
/// environment (named unitless values AND money):
/// 0. weather queries (`weather in <place>`, strict grammar only);
/// 1. conversion shape (`<number> <unit> to|in <unit>`, symbol sources);
/// 2. named-value stage (compound-name references, named money
///    assignments, `<name> in <unit>` conversions);
/// 3. natural money lines (currency marker or ISO annotation);
/// 4. date arithmetic lines (month/today ± duration);
/// 5. assignment; 6. free expression.
/// Money and date detection run BEFORE the blind word-stripping
/// fallback so currency- or date-looking input can never degenerate
/// into a leading number.
func evalLineTyped(_ line: String,
                   env: inout TypedEnv,
                   rates: Rates,
                   decimalPlaces: Int,
                   now: Date,
                   calendar: Calendar,
                   weather: WeatherContext = .empty,
                   geo: GeoContext = .empty,
                   context: NumberFormatContext = .legacy,
                   unitContext: UnitContext = .builtIns,
                   preferences: TemporalPreferences = .defaults,
                   financial: FinancialContext = .defaults,
                   random: RandomEvaluationContext? = nil,
                   localUnits: LocalUnitSystem? = nil) -> LineResult? {
    // r55: weather detection runs FIRST so `weather in London` can
    // never be misclassified as conversion or prose — but ONLY the
    // strict grammar activates it, the environment is never mutated,
    // and variables/constants named `weather` keep working outside
    // this exact shape.
    if let query = WeatherQuery.parse(line) {
        return evalWeatherLine(query, weather: weather, decimalPlaces: decimalPlaces)
    }
    // r85: the geography query lane (`location of`, `latitude of`,
    // `longitude of`, `distance between`) — the strict grammar owns
    // the line, the snapshot context answers immediately (a cached
    // coordinate resolves synchronously), a still-loading place is
    // `.skip` and a failed/unresolvable place is the localized
    // `Location unavailable` line.
    if let gq = GeoQueryParse.parse(line, context: context) {
        return evalGeoLine(gq, geo: geo, decimalPlaces: decimalPlaces, context: context)
    }
    // Everyday wording (`square root of 25`, `20 divided by 4`) is the
    // notation spelled in words: the same pipeline answers the notation.
    if let answer = MathPhrases.evaluate(line, env: &env, context: context, { text, env in
        evalLineTyped(text, env: &env, rates: rates, decimalPlaces: decimalPlaces,
                      now: now, calendar: calendar, weather: weather, geo: geo,
                      context: context, unitContext: unitContext, preferences: preferences,
                      financial: financial, random: random, localUnits: localUnits)
    }) {
        return answer
    }
    // Package 7: the strict natural statistics forms (median/count/
    // standard deviation of a list, random number between X and Y).
    if !BooleanLogic.hasAssignment(line),
       let stat = StatisticsPhraseLane.tryLine(line, context: context, random: random,
                                               decimalPlaces: decimalPlaces,
                                               variables: env.scalarDict()) {
        return stat
    }
    // r33: assignment to an ACTIVE global constant is a visible error on
    // EVERY route (single identifier, multiword natural, money RHS,
    // boolean RHS) — no fallback, no partial mutation. Constants never
    // shadow or get shadowed: an invalid/inactive constant row reserves
    // no name.
    if BooleanLogic.hasAssignment(line), let lhs = assignmentLHSName(line),
       env.isConstant(display: lhs) {
        return .error(message: "Cannot assign to constant")
    }
    // Task 4: the strict timezone lane owns timezone-shaped lines before the
    // ordinary clock/date/geo lanes (a place-qualified time is never a plain
    // clock, a date or a geo query).
    if !BooleanLogic.hasAssignment(line) {
        let temporal = TemporalContext.standard(now: now, calendar: calendar,
                                                timeZone: calendar.timeZone,
                                                context: context,
                                                preferences: preferences)
        switch TimezoneLane.tryLine(line, context: context, temporal: temporal) {
        case .result(let result):
            return result
        case .error(let message):
            return .error(message: message)
        case .notMine:
            break
        }
    }
    // temporal Task 3: the explicit `as timespan` suffix (independent of
    // the global/per-line notation) runs before the clock lane, which now
    // handles only `as laptime`/`as elapsed`.
    if !BooleanLogic.hasAssignment(line) {
        let temporal = TemporalContext.standard(now: now, calendar: calendar,
                                                timeZone: calendar.timeZone,
                                                context: context,
                                                preferences: preferences)
        if let span = TimespanLane.tryLine(line, context: context, temporal: temporal,
                                           unitContext: unitContext) {
            return span
        }
    }
    // temporal Task 4: the strict timecode lane owns timecode/frame-shaped
    // lines before the clock and mixed-unit lanes (inside it `fps` means
    // frames per second; outside it the speed alias stays ft/s).
    if !BooleanLogic.hasAssignment(line) {
        let temporal = TemporalContext.standard(now: now, calendar: calendar,
                                                timeZone: calendar.timeZone,
                                                context: context,
                                                preferences: preferences)
        switch TimecodeLane.tryLine(line, context: context, temporal: temporal,
                                    unitContext: unitContext) {
        case .result(let result):
            return result
        case .error(let message):
            return .error(message: message)
        case .notMine:
            break
        }
    }
    // temporal Task 6: the special-date lane owns `days until <holiday>`
    // before the ordinary date fallback.
    if !BooleanLogic.hasAssignment(line) {
        let temporal = TemporalContext.standard(now: now, calendar: calendar,
                                                timeZone: calendar.timeZone,
                                                context: context,
                                                preferences: preferences)
        if let special = SpecialDateLane.tryLine(line, context: context, temporal: temporal,
                                                 unitContext: unitContext) {
            return special
        }
    }
    // temporal Task 5: the work-calendar lane owns workday/work-hour-shaped
    // lines before the clock/date/unit lanes (its dated shapes consult the
    // bundled holiday profiles and fail strictly for unsupported regions).
    if !BooleanLogic.hasAssignment(line) {
        let temporal = TemporalContext.standard(now: now, calendar: calendar,
                                                timeZone: calendar.timeZone,
                                                context: context,
                                                preferences: preferences)
        switch WorkCalendarLane.tryLine(line, context: context, temporal: temporal,
                                        unitContext: unitContext) {
        case .result(let result):
            return result
        case .error(let message):
            return .error(message: message)
        case .notMine:
            break
        }
    }
    // Package 2: the strict financial phrase lane owns its exact shapes
    // before the generic money word stripping and the named-value money
    // routes. Malformed owned phrases error; unrelated prose/money keeps
    // every other lane.
    if !BooleanLogic.hasAssignment(line) {
        switch FinancialPhraseLane.tryLine(line, env: env, rates: rates,
                                           context: context, unitContext: unitContext,
                                           financial: financial) {
        case .result(let result):
            return result
        case .error(let message):
            return .error(message: message)
        case .notMine:
            break
        }
    }
    // Task 2: the strict clock/laptime lane owns clock-shaped lines before
    // the integer/mixed/date lanes (a clock is never a ratio, a date or a
    // unit expression).
    if !BooleanLogic.hasAssignment(line) {
        let temporal = TemporalContext.standard(now: now, calendar: calendar,
                                                timeZone: calendar.timeZone,
                                                context: context,
                                                preferences: preferences)
        if let clock = ClockLane.tryLine(line, context: context, temporal: temporal,
                                         unitContext: unitContext) {
            return clock
        }
    }
    // temporal Task 2: the strict timestamp/ISO lane owns timestamp-shaped
    // lines before the generic unit conversion and the ordinary date
    // fallback (no loose word stripping).
    if !BooleanLogic.hasAssignment(line) {
        let temporal = TemporalContext.standard(now: now, calendar: calendar,
                                                timeZone: calendar.timeZone,
                                                context: context,
                                                preferences: preferences)
        switch TimestampLane.tryLine(line, context: context, temporal: temporal) {
        case .result(let result):
            return result
        case .error(let message):
            return .error(message: message)
        case .notMine:
            break
        }
    }
    // r85: the exact integer lane — radix literals (`0x1F`, `0b101`,
    // `0o17`), base converters (`256 as hex`, `0x9F31 to decimal`,
    // `bin(99)`), bitwise operations (`& | xor << >>`, contextual
    // word and/or) and the base functions. Strong-trigger lines are
    // shape-owned: their failure is a visible error, never word
    // stripping. Runs before every unit/phrase lane: none of those
    // shapes carries a radix literal or bitwise glyph.
    if !BooleanLogic.hasAssignment(line),
       let i85 = IntegerLane.tryLine(line, env: env, context: context,
                                     decimalPlaces: decimalPlaces) {
        return i85
    }
    // r84: the PPI phrase lane (`1 cm in px at 326 ppi`,
    // `100 px at 326 ppi in cm`) runs FIRST: pixels are not a physical
    // length, and the phrase shape is stricter than the mixed-unit
    // shape it would otherwise fall into.
    if !BooleanLogic.hasAssignment(line),
       let px = PixelConversion.tryConvert(line, context: context,
                                           unitContext: unitContext,
                                           decimalPlaces: decimalPlaces,
                                           env: env) {
        return px
    }
    // r85: the DMS / degree lane — a STRUCTURAL trigger only (the
    // `as DMS` / `as decimal` phrases, a prime/double-prime component,
    // or a clean `<number>° [NSEW]` shape) so prose merely mentioning
    // `°` always falls through. Owned lines that do not parse are a
    // visible error.
    if !BooleanLogic.hasAssignment(line), let dms = DMSParse.tryLine(line, context: context) {
        return dms
    }
    // r84: the cooking-density phrase lane (`200 g of flour to ml`,
    // `1 cup of honey to g`) — the `of` reading is multiplication in
    // the mixed stage, so this lane must own its shape first.
    if !BooleanLogic.hasAssignment(line),
       let dens = DensityConversion.tryConvert(line, context: context,
                                               unitContext: unitContext,
                                               decimalPlaces: decimalPlaces,
                                               env: env) {
        return dens
    }
    // r84: the rate phrase (`10 km in 45 min`, `45 min in 10 km`,
    // `1 Gbit in 5 s`) and the price-per-unit phrase (`2.5 kg at €3
    // per kg`) own their exact shapes before the mixed stage — the
    // mixed shape cannot see the `in` phrase, and money symbols stop
    // the mixed scanner.
    if !BooleanLogic.hasAssignment(line),
       let rate = RatePhrases.tryRatePhrase(line, context: context,
                                            unitContext: unitContext,
                                            decimalPlaces: decimalPlaces,
                                            env: env) {
        return rate
    }
    if !BooleanLogic.hasAssignment(line),
       let price = RatePhrases.tryPricePhrase(line, context: context,
                                              unitContext: unitContext,
                                              decimalPlaces: decimalPlaces) {
        return price
    }
    // r84: mixed-unit expressions (`1 km + 1000 m`, `300 + 20 km`,
    // `10 m × 10 m`, `90 km / 3 day`, `300 km / 2.5 hours in mph`).
    // Runs BEFORE the conversion lane so a
    // shape-owned line (it tokenizes cleanly and contains a
    // `<number>␣<unit>` literal) is decided by the unit algebra — a
    // shape-owned line that fails to parse is a visible error and
    // NEVER degrades to word stripping. The specific PPI/pace/rate
    // phrases (r84) run before this stage.
    if !BooleanLogic.hasAssignment(line),
       MixedUnitLine.shape(line, context: context, unitContext: unitContext, env: env,
                           now: now, calendar: calendar) {
        if let q = MixedUnitLine.evaluate(line, env: env, context: context,
                                          rates: rates, unitContext: unitContext,
                                          now: now, calendar: calendar) {
            // Auto-convert single units (Settings → Numbers): a strict
            // stand-alone quantity is converted to the local measurement
            // system AFTER the ordinary typed evaluation, so the
            // converted value/unit is what every consumer (answer,
            // copy, tokens, aggregates, footer, export) observes. The
            // source text is never touched. `nil` = Off (the default)
            // returns the quantity unchanged.
            let q2 = LocalUnitConversion.applied(to: q, line: line,
                                                localUnits: localUnits,
                                                context: context,
                                                unitContext: unitContext,
                                                env: env)
            return .number(value: q2.presentation == .duration ? roundDuration(q2.value)
                               : roundResult(q2.value, decimalPlaces: decimalPlaces),
                           unit: q2.isPlain ? nil : q2.display.label,
                           kind: q2.presentation == .duration ? .duration : .plain,
                           fraction: nil)
        }
        return .error(message: "Invalid expression")
    }
    if let conv = tryConversion(line, rates: rates, decimalPlaces: decimalPlaces, context: context, unitContext: unitContext) {
        return conv
    }
    // r83: percentage phrase forms (`15% of 490`, `100 is 50% of
    // what`, `30% off 200`, `2/10 as fraction`, `10 to 15 as x`, the
    // terminal spaced-% conversion `20/200 %`). Runs BEFORE the
    // money/boolean stages so a strict phrase reading is never killed
    // by a shape check, and BEFORE the assignment fallback; assignment
    // lines are owned by the assignment routes (their phrase
    // right-hand sides are handled inside them — `x = 20/200 %` must
    // never be read as the spaced conversion of `x = 20/200`). A
    // matched form that FAILS is surfaced as an error; a gate failure
    // (`500 of 200` with a plain left operand) falls through untouched
    // to the legacy routes, exactly as before r83.
    if !BooleanLogic.hasAssignment(line), PercentageGrammar.percentShape(line, env: env) {
        switch PercentageGrammar.percentOutcome(line, env: env, context: context,
                                                rates: rates,
                                                unitContext: unitContext) {
        case .value(let r):
            return r
        case .error(let m):
            return .error(message: m)
        case .notPercent:
            break
        }
    }
    // Named assignment (any valid LHS, money right-hand side, a
    // multiword name with a scalar right-hand side, or — r82 — ANY
    // valid LHS with a boolean right-hand side): the answer is the
    // assigned quantity and the name is recorded typed.
    if BooleanLogic.hasAssignment(line),
       let a = NaturalCalculation.tryAssignment(line: line, env: env, context: context,
                                                rates: rates, unitContext: unitContext,
                                                random: random) {
        switch a.value {
        case .error(let m):
            // r82: a rejected boolean-looking right-hand side fails
            // strictly — no numeric/money fallback.
            return .error(message: m)
        case .money(let v, let c):
            env.set(display: a.name, qty: .money(v, code: c))
            return .money(value: v, code: c)
        case .quantity(let q):
            // A quotient whose units cancelled is an ordinary number.
            if q.isPlain {
                let v = roundResult(q.value, decimalPlaces: decimalPlaces)
                env.set(display: a.name, qty: .scalar(v))
                return .variable(name: a.name, value: v)
            }
            // r84: a unit-bearing right-hand side records a quantity.
            env.set(display: a.name, qty: .quantity(q))
            return .number(value: q.presentation == .duration ? roundDuration(q.value)
                               : roundResult(q.value, decimalPlaces: decimalPlaces),
                           unit: q.display.label,
                           kind: q.presentation == .duration ? .duration : .plain,
                           fraction: nil)
        case .intValue(let v, let radix):
            // r85: an exact integer right-hand side records the
            // full Int64 with its presentation radix.
            env.set(display: a.name, qty: .integer(value: v, radix: radix))
            return .variableInt(name: a.name, value: v, radix: radix)
        case .scalar(let v, let kind, let fraction) where a.name.contains(" "):
            env.set(display: a.name, qty: .scalar(value: v, kind: kind, fraction: fraction))
            return .variable(name: a.name, value: v, kind: kind, fraction: fraction)
        case .scalar(let v, let kind, let fraction):
            // r82: a single identifier that earned its scalar through
            // the boolean/conditional route (`x = if … then … else …`)
            // is recorded like any named value (r83: with its semantic
            // kind — a percent/multiplier right-hand side propagates).
            env.set(display: a.name, qty: .scalar(value: v, kind: kind, fraction: fraction))
            return .variable(name: a.name, value: v, kind: kind, fraction: fraction)
        case .bool(let b):
            // r82: a boolean right-hand side (single- OR multiword
            // LHS) records a real boolean — never a 0/1 scalar.
            env.set(display: a.name, qty: .bool(b))
            return .boolean(value: b)
        }
    }
    if NamedValues.referencesTypedName(line, env: env) {
        return evalNamedLine(line, env: &env, rates: rates, decimalPlaces: decimalPlaces,
                             context: context, random: random)
    }
    switch NaturalCalculation.tryMoney(line: line, env: env, context: context,
                                       rates: rates) {
    case .money(let value, let code):
        return .money(value: value, code: code)
    case .ratesUnavailable:
        return .error(message: "Rates unavailable")
    case .malformed:
        return .error(message: "Invalid expression")
    case .none:
        break
    }
    switch DateArithmetic.detect(line: line, now: now, calendar: calendar) {
    case .value(let v):
        return .date(year: v.year, month: v.month, day: v.day, showYear: v.showYear)
    case .malformed:
        return .error(message: "Invalid expression")
    case .none:
        break
    }
    // r82: boolean and conditional lines — comparisons, logical
    // expressions, boolean literals/variables and `if … then … else`
    // (value or conditional-assignment form). Boolean-looking lines
    // NEVER fall through to the word-stripping or numeric routes;
    // every other line (booleanShape false) is untouched by this
    // stage.
    if BooleanLogic.booleanShape(line, env: env) {
        // Conditional lines come first: the conditional-assignment form
        // (`if c then x = a else x = b`) DOES carry an `=`, so it must
        // be resolved before the assignment-aware skip below.
        if let cond = BooleanLogic.conditionalLine(line, env: &env, context: context,
                                                   random: random) {
            return cond
        }
        // Lines with a single assignment `=` are owned by the
        // assignment routes (boolean right-hand sides included) — the
        // free-expression boolean core never re-parses them.
        if !BooleanLogic.hasAssignment(line) {
            switch BooleanLogic.boolOutcome(line, env: env, context: context) {
            case .value(let b):
                return .boolean(value: b)
            case .error(let m):
                return .error(message: m)
            case .notBool:
                break
            }
        }
    }
    if BooleanLogic.hasAssignment(line) {
        return evalAssignment(line: line, env: &env, decimalPlaces: decimalPlaces,
                              context: context, random: random)
    }
    return evalFreeExpression(line: line, variables: typedTable(env),
                              decimalPlaces: decimalPlaces, context: context,
                              random: random)
}

// MARK: - Backward-compatible public wrappers

public func evalLine(_ line: String, variables: inout [String: Double], rates: Rates, decimalPlaces: Int, constants: [UserConstant] = [], weather: WeatherContext = .empty, geo: GeoContext = .empty, context: NumberFormatContext = .legacy, unitContext: UnitContext = .builtIns, preferences: TemporalPreferences = .defaults, financial: FinancialContext = .defaults, localUnits: LocalUnitSystem? = nil) -> LineResult? {
    // Fresh reference clock/calendar per single-line call; sheet
    // evaluation captures ONE context for the whole sheet.
    evalLine(line, variables: &variables, rates: rates, decimalPlaces: decimalPlaces,
             now: Date(), calendar: Calendar.current, constants: constants, weather: weather,
             geo: geo, context: context, unitContext: unitContext, preferences: preferences,
             financial: financial, localUnits: localUnits)
}

/// The legacy `[String: Double]` entry point: seeds a typed environment
/// from the caller's variables, runs the shared typed pipeline, and
/// writes back the scalar entries (money names never leak into the
/// untyped dictionary).
/// Legacy single-line evaluation with GLOBAL constants (r33): the
/// constants are seeded AFTER the caller's variables so an immutable
/// constant always wins over a stale seed entry.
public func evalLine(_ line: String, variables: inout [String: Double], rates: Rates,
                     decimalPlaces: Int, now: Date, calendar: Calendar,
                     constants: [UserConstant] = [], weather: WeatherContext = .empty,
                     geo: GeoContext = .empty,
                     context: NumberFormatContext = .legacy,
                     unitContext: UnitContext = .builtIns,
                     preferences: TemporalPreferences = .defaults,
                     financial: FinancialContext = .defaults,
                     localUnits: LocalUnitSystem? = nil) -> LineResult? {
    var env = TypedEnv(seed: variables)
    env.seedConstants(constants)
    let result = evalLineTyped(line, env: &env, rates: rates,
                               decimalPlaces: decimalPlaces,
                               now: now, calendar: calendar, weather: weather, geo: geo,
                               context: context, unitContext: unitContext,
                               preferences: preferences, financial: financial,
                               localUnits: localUnits)
    if result != nil {
        for (k, v) in env.scalarDict() { variables[k] = v }
    }
    return result
}

/// Evaluates a whole sheet with the STRICT ONE-RESULT-PER-LOGICAL-LINE
/// contract: the returned array has exactly one indexed `SheetLine` for
/// every element of `source.components(separatedBy: "\n")`, including
/// leading, consecutive and trailing blanks and `#` comments (each
/// `.blank`), `// ` lines (`.title`) and prose (`.skip`). Named values
/// (unitless AND money) accumulate strictly top-down in ONE shared
/// typed environment — only actual `evalLine` calls touch it, so
/// non-evaluable lines never affect it, and the result of every
/// evaluable line is exactly what the per-line evaluator produced.
/// Consumers must bind output by `sourceLineIndex`, never by position
/// after any filtering.
public func evaluateSheet(_ source: String, variables: inout [String: Double], rates: Rates, decimalPlaces: Int, constants: [UserConstant] = [], weather: WeatherContext = .empty, geo: GeoContext = .empty, context: NumberFormatContext = .legacy, unitContext: UnitContext = .builtIns, preferences: TemporalPreferences = .defaults, financial: FinancialContext = .defaults, random: RandomEvaluationContext? = nil, localUnits: LocalUnitSystem? = nil) -> [SheetLine] {
    evaluateSheet(source, variables: &variables, rates: rates, decimalPlaces: decimalPlaces,
                  now: Date(), calendar: Calendar.current, constants: constants, weather: weather,
                  geo: geo, context: context, unitContext: unitContext, preferences: preferences,
                  financial: financial, random: random, localUnits: localUnits)
}

/// Sheet evaluation with ONE captured date context and ONE shared typed
/// environment per sheet: `today`/`tomorrow`/`yesterday`, implicit
/// years and named values (unitless and money) are consistent across
/// the whole sheet.
public func evaluateSheet(_ source: String, variables: inout [String: Double], rates: Rates,
                          decimalPlaces: Int, now: Date, calendar: Calendar,
                          constants: [UserConstant] = [], weather: WeatherContext = .empty,
                          geo: GeoContext = .empty,
                          context: NumberFormatContext = .legacy,
                          unitContext: UnitContext = .builtIns,
                          preferences: TemporalPreferences = .defaults,
                          financial: FinancialContext = .defaults,
                          random: RandomEvaluationContext? = nil,
                          localUnits: LocalUnitSystem? = nil) -> [SheetLine] {
    var env = TypedEnv(seed: variables)
    // r33: global constants are available BEFORE logical line 1; local
    // values still accumulate strictly top-down.
    env.seedConstants(constants)
    // r57/r58: one shared inline-total SECTION accumulator for the
    // whole sheet — each command sums its section only and resets,
    // never mutates the env, and prior total rows never enter a new
    // section.
    // Package 7: ONE shared aggregate state (legacy totals + subtotals
    // + the grand list) fed top-down.
    var aggregate = SheetAggregateState()
    var tagAggregates = TagAggregateState()
    // Package 7: an explicit random epoch context (a fresh ephemeral
    // store when the caller has none).
    let random = random ?? RandomEvaluationContext(sheetID: nil)
    /// Package 7: names whose CURRENT value depends on rand (assigned
    /// from an executed rand or from another dynamic value); a line
    /// referencing one is dynamic too.
    var dynamicNames = Set<String>()
    var rows: [SheetLine] = []
    let lines = source.components(separatedBy: "\n")
    for (index, line) in lines.enumerated() {
        // Package 7: ONE shared structural analysis decides the line
        // kind; tags are stripped from evaluation, a divider is derived
        // metadata and `#food` is never a heading.
        let analysis = SheetLineAnalysis.parse(line)
        let result: LineResult
        var isTotalRow = false
        var metadata: SheetLineMetadata = .ordinary
        var isDynamicRow = false
        // Package 7 (bounded totals): a completed logical row that is
        // NOT a boundary and NOT a recognized legacy total occupies
        // exactly ONE legacy-section history slot — the `total last N`
        // window counts logical lines, so ineligible rows take a slot
        // with no contribution. `isDerivedRow` keeps derived aggregate
        // rows out of every section sum while they still take a slot.
        var occupiesLegacySlot = true
        var isDerivedRow = false
        switch analysis.kind {
        case .blank, .comment, .tagOnly:
            result = .blank
        case .heading:
            result = .blank
            aggregate.boundary()
            occupiesLegacySlot = false
        case .commentTitle:
            result = .title(String(analysis.source.dropFirst(2))
                .trimmingCharacters(in: .whitespaces))
        case .divider:
            result = .blank
            metadata = .divider
            aggregate.boundary()
            tagAggregates.boundary()
            occupiesLegacySlot = false
        case .totalCommand, .expression:
            let work = analysis.evaluationProjection
            random.beginLine("\(index + 1)")
            if let tagCommand = TagAggregateLane.parse(analysis) {
                let resolved = tagAggregates.resolve(tagCommand, decimalPlaces: decimalPlaces)
                result = resolved.result
                metadata = .tagAggregate
                isTotalRow = true
                isDynamicRow = resolved.isDynamic
                isDerivedRow = true
            } else if let inlineCommand = InlineTotal.parse(work, env: env) {
                let resolved = aggregate.resolveLegacyTotal(inlineCommand,
                                                            decimalPlaces: decimalPlaces)
                result = resolved.result
                if case .number = result {
                    isTotalRow = true
                    metadata = .legacyTotal
                }
                isDynamicRow = resolved.isDynamic
                // The command resolves and RESETS its section: it never
                // becomes a slot of the section it just closed.
                occupiesLegacySlot = false
            } else if let command = SheetAggregateCommand.parse(work, env: env,
                                                                context: context) {
                let resolved = resolveAggregateCommand(command, env: &env,
                                                       aggregate: &aggregate,
                                                       decimalPlaces: decimalPlaces)
                result = resolved.result
                metadata = resolved.metadata
                isTotalRow = true
                isDynamicRow = resolved.isDynamic
                isDerivedRow = true
                // A named derived assignment carries the taint onward.
                if isDynamicRow {
                    if case .namedSubtotal(let name, _) = command { dynamicNames.insert(name) }
                    if case .namedGrandTotal(let name) = command { dynamicNames.insert(name) }
                }
            } else if let eval = evalLineTyped(work, env: &env, rates: rates,
                                               decimalPlaces: decimalPlaces,
                                               now: now, calendar: calendar, weather: weather,
                                               geo: geo,
                                               context: context, unitContext: unitContext,
                                               preferences: preferences,
                                               financial: financial,
                                               random: random,
                                               localUnits: localUnits) {
                result = eval
                // Package 7 (execution-aware dynamics): the line is
                // dynamic when the evaluation ACTUALLY consumed a rand
                // sample, or when it references a name whose value is
                // dynamic. Lexical text never decides.
                let consumed = random.didConsumeRandom
                let referencedDynamic = NamedValues.matches(in: work, env: env)
                    .contains { dynamicNames.contains($0.entry.display) }
                if consumed || referencedDynamic {
                    isDynamicRow = true
                    metadata = .dynamic
                    if let lhs = assignmentLHSName(work) { dynamicNames.insert(lhs) }
                }
                let eligible = SheetAggregateState.contribution(of: result,
                                                                projection: work)
                tagAggregates.observe(tags: analysis.tags, value: eligible,
                                      isDynamic: isDynamicRow)
            } else {
                result = .skip
            }
        }
        // ONE observation per completed logical row (the tail keeps the
        // two sheet loops symmetric and makes double-counting
        // impossible); boundaries and legacy totals reset instead.
        if occupiesLegacySlot {
            aggregate.observe(result: result,
                              projection: analysis.evaluationProjection,
                              isDerived: isDerivedRow, isDynamic: isDynamicRow)
        }
        rows.append(SheetLine(sourceLineIndex: index, result: result,
                              isTotal: isTotalRow, metadata: metadata,
                              isDynamic: isDynamicRow))
    }
    for (k, v) in env.scalarDict() { variables[k] = v }
    return rows
}

/// Declared names, legacy and natural: single ASCII identifiers
/// (`x = 1`) AND bounded multiword natural names (`monthly rent = $5`)
/// — the same LHS grammar the evaluator accepts (r82: through the
/// shared `=` recognizer, so `==`/`!=`/`<=`/`>=` never declare).
public func declaredVariables(_ source: String) -> [String: Bool] {
    var dict: [String: Bool] = [:]
    for line in source.components(separatedBy: "\n") {
        if let split = BooleanLogic.assignmentSplit(line) {
            let lhs = split.lhs
            if let natural = NaturalCalculation.naturalLHS(lhs) {
                dict[natural] = true
                continue
            }
            let trimmed = lhs.trimmingCharacters(in: .whitespaces)
            if isValidIdentifier(trimmed) {
                dict[trimmed] = true
                continue
            }
        }
        if let regex = assignmentPattern {
            let ns = line as NSString
            if let m = regex.firstMatch(in: line, range: NSRange(location: 0, length: ns.length)), m.numberOfRanges >= 2 {
                let name = ns.substring(with: m.range(at: 1))
                dict[name] = true
            }
        }
    }
    return dict
}

/// Overflow-safe display formatting — a thin alias for the single shared
/// formatter (`formatDisplayValue`). The previous implementation trapped
/// on values above Int64.max via a direct `Int64(value)` cast.
public func formatNumberForDisplay(_ value: Double) -> String {
    formatDisplayValue(value)
}
