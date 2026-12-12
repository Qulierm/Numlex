import Foundation

/// The per-marker evaluation state reported for editor rendering and
/// clipboard text. The display is ALWAYS derived from the current source
/// line result — no snapshot is ever stored.
public struct TokenResolution: Equatable, Sendable {
    public enum State: Equatable, Sendable {
        /// The source line currently evaluates to a finite number or a
        /// variable: the token is active and shows the full quantity.
        case active(value: Double, unit: String?, display: String)
        /// r83: an active token whose answer carries a SEMANTIC kind —
        /// a percent (`20%`), a fraction (`1/5`) or a multiplier
        /// (`1.5x`). The display is the kinded string and the kind
        /// rides along so expressions treat the token contextually
        /// (`200 + TOKEN` reads the percent like the `200 + 20%`
        /// literal) and copies stay kinded.
        case activeKinded(value: Double, unit: String?, kind: NumericKind,
                          fraction: Rational?, display: String)
        /// r82: the source line evaluates to a boolean — a DISTINCT
        /// resolution (never a 0/1 Double): the capsule shows the
        /// lowercase word and the token joins logical expressions.
        case activeBool(value: Bool, display: String)
        /// r85: the source line is an EXACT base answer — the capsule
        /// shows the base text and the token participates in bitwise
        /// and base-conversion expressions with its exact Int64
        /// (never a Double as truth).
        case activeInteger(value: Int64, radix: Int, display: String)
        /// r85: the source line is a location answer — the token is a
        /// coordinate (a distance-query operand).
        case activeCoordinate(coordinate: GeoCoordinate,
                              placeName: String,
                              country: String?,
                              display: String)
        /// The source line is missing or invalid: the token stays in
        /// place, inactive, displaying its remembered label.
        case broken(line: Int)
    }
    /// UTF-16 offset of the marker in the sheet content.
    public let location: Int
    public let state: State
    public init(location: Int, state: State) {
        self.location = location
        self.state = state
    }
}

/// Reference-aware evaluation. The STRICT ONE-RESULT-PER-LOGICAL-LINE
/// contract of `evaluateSheet` is preserved (one indexed `SheetLine` per
/// element of `content.components(separatedBy: "\n")`) plus one
/// `TokenResolution` per U+FFFC marker found in the content.
///
/// Rules:
/// - A token resolves to the CURRENT result of its source line (by
///   stable line ID, never index): `.number(v, unit)` stays
///   (v, unit), `.variable(_, v)` becomes the unitless (v, nil).
/// - Only sources STRICTLY ABOVE the token line resolve: a forward or
///   circular reference cannot hang the top-down pass — it is simply
///   broken. A source that evaluates to anything else (error, blank,
///   conversion-prose, non-finite) breaks the token too.
/// - A bare token line (the marker plus whitespace only) shows the
///   full referenced quantity; when broken it is `.brokenToken` and
///   displays the remembered `Line N` label.
/// - In a larger expression a unitless token is a numeric operand; a
///   unit-bearing token takes part with strict quantity rules (scalar
///   × / ÷, same-unit + / −, same-unit ÷ ratio, `token to <unit>`
///   conversion). Incompatible algebra is a generic hidden error —
///   never a stale value.
public func resolveSheet(
    content: String,
    lineIDs: [UUID],
    references: [AnswerReference],
    rates: Rates,
    decimalPlaces: Int,
    constants: [UserConstant] = [],
    weather: WeatherContext = .empty,
    geo: GeoContext = .empty,
    context: NumberFormatContext = .legacy,
    unitContext: UnitContext = .builtIns,
    preferences: TemporalPreferences = .defaults,
    financial: FinancialContext = .defaults,
    random: RandomEvaluationContext? = nil,
    localUnits: LocalUnitSystem? = nil
) -> (lines: [SheetLine], tokens: [TokenResolution]) {
    resolveSheet(content: content, lineIDs: lineIDs, references: references,
                 rates: rates, decimalPlaces: decimalPlaces,
                 now: Date(), calendar: Calendar.current,
                 constants: constants, weather: weather, geo: geo, context: context,
                 unitContext: unitContext, preferences: preferences,
                 financial: financial, random: random, localUnits: localUnits)
}

/// Reference-aware sheet evaluation with ONE captured date context per
/// sheet (`today`/implicit years stay consistent across the sheet) and,
/// when given, the GLOBAL user constants (r33) available before line 1
/// on every path — normal lines, reference-token lines and their
/// expression algebra alike.
public func resolveSheet(
    content: String,
    lineIDs: [UUID],
    references: [AnswerReference],
    rates: Rates,
    decimalPlaces: Int,
    now: Date,
    calendar: Calendar,
    constants: [UserConstant] = [],
    weather: WeatherContext = .empty,
    geo: GeoContext = .empty,
    context: NumberFormatContext = .legacy,
    unitContext: UnitContext = .builtIns,
    preferences: TemporalPreferences = .defaults,
    financial: FinancialContext = .defaults,
    random: RandomEvaluationContext? = nil,
    localUnits: LocalUnitSystem? = nil
) -> (lines: [SheetLine], tokens: [TokenResolution]) {
    let lines = content.components(separatedBy: "\n")
    var idToIndex: [UUID: Int] = [:]
    for (i, id) in lineIDs.enumerated() where idToIndex[id] == nil { idToIndex[id] = i }
    var refAt: [Int: AnswerReference] = [:]
    for r in references { refAt[r.location] = r }

    // UTF-16 document offset of every logical line's start.
    var docOffsets: [Int] = []
    var acc = 0
    for line in lines {
        docOffsets.append(acc)
        acc += (line as NSString).length + 1
    }

    // ONE shared typed environment for the whole sheet: named values
    // (unitless AND money) declared above a token line are visible to
    // it, exactly like in `evaluateSheet`. r33: global constants are
    // seeded first and are IMMUTABLE on every assignment route.
    var env = TypedEnv()
    env.seedConstants(constants)
    var memo: [Int: LineResult] = [:]
    var tokenStates: [Int: TokenResolution.State] = [:]

    /// Scalar view of the environment for the legacy `[String: Double]`
    /// expression plumbing: unitless names under their display name,
    /// money names by their raw value (a money name used as a plain
    /// operand keeps the surrounding quantity's unit).
    func varsAll() -> [String: Double] {
        var d: [String: Double] = [:]
        for e in env.entries {
            switch e.qty {
            case .scalar(let v, _, _) where v.isFinite: d[e.display] = v
            case .money(let v, _) where v.isFinite: d[e.display] = v
            default: break
            }
        }
        return d
    }

    func plainLine(_ line: String) -> LineResult {
        // Exactly the line-kind handling `evaluateSheet` uses.
        if line.trimmingCharacters(in: .whitespaces).isEmpty || line.hasPrefix("#") {
            return .blank
        }
        if line.hasPrefix("// ") {
            return .title(String(line.dropFirst(2)).trimmingCharacters(in: .whitespaces))
        }
        if line.hasPrefix("//") { return .blank }
        if let eval = evalLineTyped(line, env: &env, rates: rates, decimalPlaces: decimalPlaces,
                                    now: now, calendar: calendar, weather: weather,
                                    geo: geo,
                                    context: context, unitContext: unitContext,
                                    preferences: preferences,
                                    financial: financial,
                                    random: random,
                                    localUnits: localUnits) {
            return eval
        }
        return .skip
    }

    func evalTokenLine(_ line: String, _ index: Int, _ docStart: Int,
                       _ random: RandomEvaluationContext?) -> LineResult {
        // r33: constant-assignment guard on the token route too — the
        // token lines bypass `evalLineTyped` entirely.
        // r82: the shared `=` recognizer (comparison operators never
        // enter the assignment route).
        if let split = BooleanLogic.assignmentSplit(line) {
            let lhs = split.lhs.trimmingCharacters(in: .whitespaces)
            if env.isConstant(display: lhs) {
                return .error(message: "Cannot assign to constant")
            }
        }
        let ns = line as NSString
        // Collect marker positions (UTF-16 within the line).
        var markerPos: [Int] = []
        var refsHere: [AnswerReference?] = []
        var p = 0
        while p < ns.length {
            if ns.character(at: p) == answerTokenMarkerUTF16 {
                markerPos.append(p)
                refsHere.append(refAt[docStart + p])
            }
            p += 1
        }
        // Resolve every marker to a quantity or mark it broken.
        var quantities: [Qty?] = []
        var anyBroken = false
        for (k, pos) in markerPos.enumerated() {
            let docPos = docStart + pos
            guard let ref = refsHere[k] else {
                // Orphan marker (no sidecar): treated as broken.
                tokenStates[docPos] = .broken(line: 1)
                quantities.append(nil)
                anyBroken = true
                continue
            }
            guard let srcIdx = idToIndex[ref.sourceLineID], srcIdx < index else {
                // Missing source or forward reference: broken, no hang.
                tokenStates[docPos] = .broken(line: ref.labelLine)
                quantities.append(nil)
                anyBroken = true
                continue
            }
            guard !dynamicIndices.contains(srcIdx) else {
                // Package 7: a dynamic (rand-dependent) source row is
                // never tokenizable — the reference breaks.
                tokenStates[docPos] = .broken(line: ref.labelLine)
                quantities.append(nil)
                anyBroken = true
                continue
            }
            guard let src = memo[srcIdx] else {
                tokenStates[docPos] = .broken(line: ref.labelLine)
                quantities.append(nil)
                anyBroken = true
                continue
            }
            switch src {
            case .number(let v, let u, let kind, let fraction) where v.isFinite:
                // The shared quantity display: currency units render
                // through the money presentation (`$600.00`), every
                // other unit keeps `<value> <unit>`. r83: a SEMANTIC
                // kind rides along with its kinded display (`20%`,
                // `1/5`, `1.5x`).
                if kind != .plain {
                    let display = AnswerDisplay.formatKinded(v, unit: u,
                                                              kind: kind, fraction: fraction,
                                                              decimalPlaces: decimalPlaces,
                                                              context: context)
                    tokenStates[docPos] = .activeKinded(value: v, unit: u, kind: kind,
                                                        fraction: fraction, display: display)
                } else {
                    let display = formatQuantity(v, unit: u, decimalPlaces: decimalPlaces,
                                                          context: context)
                    tokenStates[docPos] = .active(value: v, unit: u, display: display)
                }
                quantities.append(Qty(v: v, unit: u, kind: kind, fraction: fraction))
            case .money(let v, let code) where v.isFinite:
                // A money source is a live quantity carrying the ISO
                // code — tokenizable and convertible (`<token> in EUR`).
                let display = formatMoney(v, code: code, context: context)
                tokenStates[docPos] = .active(value: v, unit: code, display: display)
                quantities.append(Qty(v: v, unit: code))
            case .variable(_, let v, let kind, let fraction) where v.isFinite:
                // A variable source is a unitless quantity (a named value
                // can never carry a unit), but it KEEPS its semantic kind:
                // a token minted from `p = 10% + 20%` must display, copy and
                // evaluate exactly like the name `p` — otherwise the linked
                // arithmetic silently loses the contextual percent behaviour
                // and the kinded strictness guards see a plain number. This
                // mirrors the `.number` branch above.
                if kind != .plain {
                    let display = AnswerDisplay.formatKinded(v, unit: nil,
                                                              kind: kind, fraction: fraction,
                                                              decimalPlaces: decimalPlaces,
                                                              context: context)
                    tokenStates[docPos] = .activeKinded(value: v, unit: nil, kind: kind,
                                                        fraction: fraction, display: display)
                } else {
                    let display = formatDisplayValue(v, decimalPlaces: decimalPlaces,
                                                     context: context)
                    tokenStates[docPos] = .active(value: v, unit: nil, display: display)
                }
                quantities.append(Qty(v: v, unit: nil, kind: kind, fraction: fraction))
            case .boolean(let b):
                // r82: a boolean source is a live BOOLEAN token — a
                // distinct resolution that shows the lowercase word
                // and feeds the typed boolean engine, never a 0/1.
                let display = b ? "true" : "false"
                tokenStates[docPos] = .activeBool(value: b, display: display)
                quantities.append(Qty(v: 0, unit: nil, boolValue: b))
            case .integer(let v, let radix):
                // r85: an EXACT base token — its Int64 value rides
                // alongside (the token algebra runs the exact engine)
                // and a plain-Double quantity is provided for the
                // ordinary arithmetic fallback.
                let display = radix == 10
                    ? IntLiteral.formatDecimal(v, context: context)
                    : IntLiteral.format(v, radix: radix)
                tokenStates[docPos] = .activeInteger(value: v, radix: radix, display: display)
                quantities.append(Qty(v: Double(v), unit: nil))
            case .variableInt(_, let v, let radix):
                let display = radix == 10
                    ? IntLiteral.formatDecimal(v, context: context)
                    : IntLiteral.format(v, radix: radix)
                tokenStates[docPos] = .activeInteger(value: v, radix: radix, display: display)
                quantities.append(Qty(v: Double(v), unit: nil))
            case .location(let name, let country, let coord):
                // r85: a coordinate token (a distance-query operand).
                let display = GeoPresentation.coordinateText(coord, context: context)
                tokenStates[docPos] = .activeCoordinate(coordinate: coord,
                                                        placeName: name,
                                                        country: country,
                                                        display: display)
                quantities.append(nil)
            default:
                // Error, blank, prose, non-finite: the token is inactive.
                tokenStates[docPos] = .broken(line: ref.labelLine)
                quantities.append(nil)
                anyBroken = true
            }
        }

        let isBare = {
            markerPos.count == 1
                && (line as NSString)
                    .replacingCharacters(in: NSRange(location: markerPos[0], length: 1), with: "")
                    .trimmingCharacters(in: .whitespaces).isEmpty
        }()
        if isBare {
            if anyBroken {
                return .brokenToken(line: refsHere[0]?.labelLine ?? 1)
            }
            // r85: a bare base or location token shows the FULL source
            // answer (the exact base text / the coordinate pair), never
            // a Decimal approximation.
            let st0 = tokenStates[docStart + markerPos[0]]
            if case .activeInteger(let v, let radix, _) = st0 {
                return .integer(value: v, radix: radix)
            }
            if case .activeCoordinate(let c, let name, let country, _) = st0 {
                return .location(name: name, country: country, coordinate: c)
            }
            if let q = quantities[0] {
                // r82: a bare boolean token shows its lowercase word
                // as a real boolean answer (copyable, tokenizable,
                // never numeric).
                if let b = q.boolValue {
                    return .boolean(value: b)
                }
                // r83: a percent/fraction/multiplier token answers
                // with its semantic kind (displayed `20%`, `1/5`,
                // `1.5x`), never as a plain 0.2/0.2/1.5.
                if q.kind != .plain || q.fraction != nil {
                    return .number(value: roundResult(q.v, decimalPlaces: decimalPlaces),
                                   unit: q.unit, kind: q.kind, fraction: q.fraction)
                }
                return .number(value: roundResult(q.v, decimalPlaces: decimalPlaces), unit: q.unit)
            }
        }
        if anyBroken {
            // A broken token inside a larger expression hides a generic
            // error — the line never shows a stale snapshot.
            return .error(message: "Invalid reference")
        }

        // Calendar date arithmetic with linked duration MAGNITUDES
        // (`today + <token> days`). Claimed only when the line is already
        // date-shaped with the markers standing in as plain integers, so
        // every other token line keeps its existing route.
        if let dated = linkedDateArithmeticResult(line: line,
                                                 markerPositions: markerPos,
                                                 quantities: quantities,
                                                 now: now,
                                                 calendar: calendar) {
            return dated
        }

        // Everyday wording around answers (`average of <token> and
        // <token>`): the tokens stand in as named values on the same
        // phrase route. Measurements stay with the routes below.
        var tokenEnv = env
        var namedLine = line
        var phraseReady = true
        for (k, pos) in markerPos.enumerated().reversed() {
            guard let q = quantities[k], q.boolValue == nil,
                  q.unit == nil || isCurrencyCode(q.unit) else { phraseReady = false; break }
            let name = "phrasetoken\(k)"
            tokenEnv.set(display: name, qty: q.unit.map { .money(q.v, code: $0) }
                ?? .scalar(value: q.v, kind: q.kind, fraction: q.fraction))
            namedLine = (namedLine as NSString)
                .replacingCharacters(in: NSRange(location: pos, length: 1), with: name)
        }
        if phraseReady,
           let answer = MathPhrases.evaluate(namedLine, env: &tokenEnv, context: context, { text, env in
               evalLineTyped(text, env: &env, rates: rates, decimalPlaces: decimalPlaces,
                             now: now, calendar: calendar, weather: weather, geo: geo,
                             context: context, unitContext: unitContext, preferences: preferences,
                             financial: financial, random: random, localUnits: localUnits)
           }) {
            if let lhs = BooleanLogic.assignmentSplit(line)?.lhs.trimmingCharacters(in: .whitespaces),
               let named = tokenEnv.entry(display: lhs) {
                env.set(display: lhs, qty: named.qty)
            }
            return answer
        }

        let qtyByPos: [Int: Qty] = Dictionary(
            uniqueKeysWithValues: markerPos.enumerated().compactMap { k, pos in
                quantities[k].map { (pos, $0) }
            }
        )

        // Package 2: financial phrases with token money operands
        // (`<token> after 3 years at 7%`, `<token> invested <token2>
        // returned`). The resolver maps a marker-only operand to its
        // resolved money quantity by exact UTF-16 position; the lane
        // itself owns the phrase grammar and formulas.
        if markerPos.count <= 2 {
            let leading = (line as NSString).range(of: "^[ \\t]*",
                                                   options: .regularExpression).length
            let trimmedLine = (line as NSString).substring(from: leading)
                .trimmingCharacters(in: .whitespaces)
            let tokenResolver: FinancialPhraseLane.MoneyResolver = { text, offset in
                let absolute = offset + leading
                if let k = markerPos.firstIndex(of: absolute) {
                    guard let q = quantities[k] else { return .none }
                    if let unit = q.unit, isCurrencyCode(unit) {
                        return .money(value: q.v, code: unit)
                    }
                    return .malformed
                }
                switch NaturalCalculation.moneyOutcome(text, env: env,
                                                       context: context, rates: rates) {
                case .money(let v, let c): return .money(value: v, code: c)
                case .ratesUnavailable: return .ratesUnavailable
                case .malformed: return .malformed
                case .none: return .none
                }
            }
            switch FinancialPhraseLane.tryLine(trimmedLine, env: env, rates: rates,
                                               context: context,
                                               unitContext: unitContext,
                                               financial: financial,
                                               decimalPlaces: decimalPlaces,
                                               resolver: tokenResolver) {
            case .result(let result):
                return result
            case .error(let message):
                return .error(message: message)
            case .notMine:
                break
            }
        }

        // r83: a percentage phrase with a marker standing in an
        // operand (`TOKEN is what % of 200`, `15% of TOKEN`,
        // `TOKEN as fraction`). Markers become word placeholders so
        // the grammar sees them as named operands; the token's OWN
        // kind (percent/multiplier/fraction) decides the percent-ish
        // gates, exactly like a named value. A gate failure (a plain
        // token in a percent slot) falls through to the routes below,
        // which read the line exactly as before.
        var subLine = line
        for (k, pos) in markerPos.enumerated().reversed() {
            subLine = (subLine as NSString)
                .replacingCharacters(in: NSRange(location: pos, length: 1),
                                     with: "r83tok\(k)")
        }
        if let m = PercentageGrammar.match(line: subLine, env: env) {
            var ops: [PercentageGrammar.OperandValue] = []
            var failed = false
            for p in m.operandPieces {
                if p.isWord, let w = p.word(), w.hasPrefix("r83tok"),
                   let k = Int(w.dropFirst("r83tok".count)) {
                    guard let q = quantities[k] else { failed = true; break }
                    let currency = q.unit.flatMap { isCurrencyCode($0) ? $0 : nil }
                    ops.append(PercentageGrammar.OperandValue(
                        value: q.v, kind: q.kind,
                        shape: shapeForTokenKind(q.kind),
                        currency: currency, fraction: q.fraction))
                } else {
                    let named: String? = p.isWord ? p.text : nil
                    switch PercentageGrammar.operandValue(
                            p.text, named: named, env: env, context: context,
                            rates: rates) {
                    case .success(let v):
                        ops.append(v)
                    case .failure(.ratesUnavailable):
                        return .error(message: "Rates unavailable")
                    case .failure(.malformed):
                        failed = true
                        break
                    }
                    if failed { break }
                }
            }
            if failed {
                return .error(message: "Invalid reference")
            }
            if let r = m.form.eval(ops) {
                switch r {
                case .number(let v, let u, let k, let f):
                    guard v.isFinite else { return .error(message: "Invalid expression") }
                    return .number(value: roundResult(v, decimalPlaces: decimalPlaces),
                                   unit: u, kind: k, fraction: f)
                case .money(let v, let c):
                    return .money(value: roundResult(v, decimalPlaces: decimalPlaces), code: c)
                default:
                    break
                }
            }
            // A matched form whose gate failed: fall through — the
            // routes below read the line exactly as they always did.
        } else {
            // A DANGLING phrase (missing value operand) fails safely
            // instead of degrading to the token-expression routes.
            let pcs = PercentageGrammar.pieces(of: subLine) ?? []
            let dangling = PercentageGrammar.forms(env: env).contains {
                if case .dangling = PercentageGrammar.matchResult(form: $0, pcs: pcs, env: env) {
                    return true
                }
                return false
            }
            if dangling {
                return .error(message: "Invalid expression")
            }
        }

        // Conversion shape: exactly one marker, then `to <unit>` or
        // `in <unit>` (identical semantics). r91: the linked value is
        // substituted into an ordinary conversion line and routed through
        // the ONE conversion engine, so a UNITLESS linked answer may take
        // an explicitly typed source unit (`<token> mg to kg`) exactly
        // like a typed literal — while a token that already carries a
        // unit keeps its `<token> to <target>` form. The document is
        // never rewritten; only an evaluation copy is built.
        if markerPos.count == 1,
           let q = quantities[0],
           q.boolValue == nil,
           q.v.isFinite,
           // A unitless token may only acquire a unit here when it is a
           // PLAIN value: a percent/fraction/multiplier keeps its
           // semantic kind and can never be relabeled as a physical
           // unit (`20% mg to kg` is meaningless). A token that already
           // carries a unit keeps its kind and existing behavior.
           q.unit != nil || q.kind == .plain,
           let bridged = linkedConversionResult(line: line,
                                                markerAt: markerPos[0],
                                                value: q.v,
                                                carriedUnit: q.unit,
                                                rates: rates,
                                                decimalPlaces: decimalPlaces,
                                                context: context,
                                                unitContext: unitContext) {
            return bridged
        }

        // Assignment: `name = <token expression>`.
        if let split = BooleanLogic.assignmentSplit(line),
           split.lhs.rangeOfCharacter(from: CharacterSet(charactersIn: String(answerTokenMarker))) == nil {
            let lhs = split.lhs.trimmingCharacters(in: .whitespaces)
            let rhs = split.rhs
            if isValidReferenceIdentifier(lhs) {
                // r33: token-expression assignment to an active global
                // constant is blocked exactly like the other routes.
                if env.isConstant(display: lhs) {
                    return .error(message: "Cannot assign to constant")
                }
                // r82: the assignment `=` position is exactly the
                // (untrimmed) LHS length — never a comparison `==`.
                let eqUTF16 = (split.lhs as NSString).length
                let rhsQuantities: [Qty] = qtyByPos
                    .filter { $0.key > eqUTF16 }
                    .sorted(by: { $0.key < $1.key })
                    .map { $0.value }
                // r47: a UNITLESS function/power right-hand side goes
                // through the ONE shared strict engine (markers become
                // collision-proof placeholders) — `x = sqrt(<M>)`,
                // `x = sum(<M>, <M>, 2)`, `x = <M> ^ 2`. The env is
                // updated ONLY on success; unit-bearing or money
                // arguments fail safely (no implicit stripping).
                let rhsAllUnitless = !rhsQuantities.isEmpty
                    && rhsQuantities.allSatisfy { $0.unit == nil }
                // r82: a BOOLEAN right-hand side (explicit boolean
                // syntax, a logical word, or a boolean token) goes
                // through the ONE shared typed engine — placeholders
                // carry their real types, so arithmetic on a boolean
                // token fails strictly and a money token can never
                // coerce. The name is recorded as a real boolean.
                if BooleanLogic.isBoolLikely(rhs, env: env)
                        || rhsQuantities.contains(where: { $0.boolValue != nil }) {
                    var tvars: [String: TypedScalar] = [:]
                    for e in env.entries {
                        switch e.qty {
                        case .scalar(let v, _, _) where v.isFinite: tvars[e.display] = .number(v)
                        case .bool(let b): tvars[e.display] = .bool(b)
                        default: break
                        }
                    }
                    for (k, q) in rhsQuantities.enumerated() {
                        if let b = q.boolValue { tvars[namePlaceholder(k)] = .bool(b) }
                        else if q.unit == nil, q.v.isFinite { tvars[namePlaceholder(k)] = .number(q.v) }
                        // Unit/money tokens stay absent: they fail
                        // safely in a boolean context.
                    }
                    if let r = try? typedBoolResult(
                            text: rhs,
                            variables: tvars,
                            decimalPlaces: decimalPlaces,
                            context: context) {
                        switch r {
                        case .boolean(let b):
                            env.set(display: lhs, qty: .bool(b))
                            return .boolean(value: b)
                        case .number(let v, nil, let kind, let fraction):
                            // A conditional value branch may pick a
                            // scalar: record it like any assignment
                            // (r83: with its semantic kind).
                            env.set(display: lhs, qty: .scalar(v))
                            return .variable(name: lhs, value: v)
                        default:
                            break
                        }
                    }
                    return .error(message: "Invalid expression")
                }
                if rhsAllUnitless,
                   FunctionCalls.hasCallHead(rhs) || rhs.contains("^") {
                    let exprRhs = replacingTokenMarkers(rhs)
                    var extra: [String: Double] = [:]
                    for (k, q) in rhsQuantities.enumerated() where q.v.isFinite {
                        extra[namePlaceholder(k)] = q.v
                    }
                    if let (v, codes) = strictExprCore(exprRhs, env: env, extraVars: extra,
                                                       random: random),
                       codes.isEmpty, v.isFinite {
                        env.set(display: lhs, qty: .scalar(v))
                        return .variable(name: lhs, value: roundResult(v, decimalPlaces: decimalPlaces))
                    }
                    return .error(message: "Invalid expression")
                }
                var rhsMap: [Int: Qty] = [:]
                for (pos, q) in qtyByPos where pos > eqUTF16 {
                    // Re-key markers relative to the right-hand side.
                    rhsMap[pos - eqUTF16 - 1] = q
                }
                do {
                    let q = try TokenExpr.evaluate(rhs, markerQuantities: rhsMap, vars: varsAll(),
                                             context: context, rates: rates,
                                             unitContext: unitContext)
                    // A currency-typed right-hand side records MONEY
                    // (the anchor is the first money operand in the
                    // token algebra); every other unit stays rejected —
                    // no measurement becomes a scalar silently.
                    if let unit = q.unit, isCurrencyCode(unit) {
                        let code = unit.uppercased()
                        env.set(display: lhs, qty: .money(q.v, code: code))
                        return .money(value: roundResult(q.v, decimalPlaces: decimalPlaces),
                                      code: code)
                    }
                    guard q.unit == nil else { return .error(message: "Units cannot be assigned") }
                    env.set(display: lhs, qty: .scalar(q.v))
                    return .variable(name: lhs, value: roundResult(q.v, decimalPlaces: decimalPlaces))
                } catch TokenExpr.ExprError.ratesUnavailable {
                    return .error(message: "Rates unavailable")
                } catch {
                    return .error(message: "Invalid expression")
                }
            }
            return .error(message: "Invalid assignment")
        }

        // r47: UNITLESS function/power token lines route through the
        // ONE shared strict engine (markers become collision-proof
        // placeholders — parser semantics are never duplicated in
        // TokenExpr): `sqrt(<M>)`, `sum(<M>, <M>, 2)`, `round(<M>/3, 2)`,
        // `<M> ^ 2`, nested with numbers, variables and constants. Each
        // marker keeps its own identity/location/state (the states were
        // already resolved above). A unit-bearing or currency-token
        // argument to any function or power fails safely below in the
        // quantity parser; unitless lines WITHOUT a call shape or `^`
        // keep the legacy route byte-for-byte.
        let allUnitless = quantities.allSatisfy { q in
            q.map { $0.unit == nil } ?? false
        }
        // r82: a BOOLEAN-shaped token line — explicit comparison/logical
        // syntax, a logical word, or a boolean token anywhere — routes
        // through the ONE shared typed engine: placeholders carry their
        // real types, so `and`/`or`/`not`/comparisons/if-then-else
        // evaluate strictly, arithmetic on a boolean token fails
        // deterministically, and unit/money tokens can never coerce
        // into a boolean context. Non-boolean token lines keep the
        // legacy routes byte-for-byte.
        // r85: a STRONG-trigger base line (radix literal, base
        // phrase/function, bitwise glyph, xor) or a `distance between`
        // geo query with coordinate tokens — exact Int64 / pure geo
        // math, never the boolean engine and never a Double.
        if let r85 = r85TokenPass(line: line, markerPos: markerPos, docStart: docStart,
                                  tokenStates: tokenStates, env: env, geo: geo,
                                  context: context, decimalPlaces: decimalPlaces) {
            return r85
        }
        let hasBoolToken = quantities.contains { $0?.boolValue != nil }
        if BooleanLogic.isBoolLikely(line, env: env) || hasBoolToken {
            var tvars: [String: TypedScalar] = [:]
            for e in env.entries {
                switch e.qty {
                case .scalar(let v, _, _) where v.isFinite: tvars[e.display] = .number(v)
                case .bool(let b): tvars[e.display] = .bool(b)
                default: break
                }
            }
            for (k, q) in quantities.enumerated() {
                guard let q else { continue }
                if let b = q.boolValue { tvars[namePlaceholder(k)] = .bool(b) }
                else if q.unit == nil, q.v.isFinite { tvars[namePlaceholder(k)] = .number(q.v) }
            }
            if let r = try? typedBoolResult(
                    text: line,
                    variables: tvars,
                    decimalPlaces: decimalPlaces,
                    context: context) {
                return r
            }
            // r85: `TOKEN and 5` / `TOKEN | 3` — a word-form bitwise
            // line the boolean engine cannot type: the exact engine
            // owns it when its WEAK trigger is present.
            if let r85 = r85TokenPass(line: line, markerPos: markerPos, docStart: docStart,
                                      tokenStates: tokenStates, env: env, geo: geo,
                                      context: context, decimalPlaces: decimalPlaces,
                                      weakOnly: true) {
                return r85
            }
            return .error(message: "Invalid expression")
        }
        if allUnitless,
           NaturalCalculation.markerOccurrences(in: line).isEmpty,
           FunctionCalls.hasCallHead(line) || line.contains("^") {
            let exprLine = replacingTokenMarkers(line)
            var extra: [String: Double] = [:]
            for (k, q) in quantities.enumerated() {
                if let q, q.v.isFinite { extra[namePlaceholder(k)] = q.v }
            }
            if let (v, codes) = strictExprCore(exprLine, env: env, extraVars: extra,
                                               random: random),
               codes.isEmpty, v.isFinite {
                return .number(value: roundResult(v, decimalPlaces: decimalPlaces), unit: nil)
            }
            return .error(message: "Invalid expression")
        }

        // General quantity expression. Money-context lines (a currency
        // marker, or token quantities carrying currency units) mask the
        // bounded neutral prose FIRST — range-preserving, so every
        // U+FFFC marker stays at its original offset; any other
        // surviving word is a hidden generic error, never a numeric
        // fallback.
        let tokenUnits = quantities.compactMap { $0?.unit }
        let moneyCtx = NaturalCalculation.isMoneyContext(line: line, tokenUnits: tokenUnits)
        let exprLine: String
        if moneyCtx, let stripped = NaturalCalculation.stripTokenProse(
            line: line, variables: varsAll(), moneyContext: true) {
            exprLine = stripped
        } else if moneyCtx {
            return .error(message: "Invalid expression")
        } else {
            exprLine = line
        }
        do {
            let q = try TokenExpr.evaluate(exprLine, markerQuantities: qtyByPos, vars: varsAll(),
                                            context: context, rates: rates,
                                            unitContext: unitContext)
            // Currency units are carried as the quantity's unit label:
            // the shared `formatQuantity` renders them through
            // `formatMoney` (`$920.00`), exactly like a bare money
            // token — one result shape for every token quantity.
            // r83: semantic kinds ride the result (`TOKEN + TOKEN` =
            // 40% when both are 20% tokens; `200 + TOKEN` stays a
            // plain 220 contextual sum).
            if q.kind != .plain || q.fraction != nil {
                return .number(value: roundResult(q.v, decimalPlaces: decimalPlaces),
                               unit: q.unit, kind: q.kind, fraction: q.fraction)
            }
            return .number(value: roundResult(q.v, decimalPlaces: decimalPlaces), unit: q.unit)
        } catch TokenExpr.ExprError.ratesUnavailable {
            // A cross-currency token arithmetic whose pair is missing
            // from the current table: the explicit state, never the
            // generic error and never a fabricated rate.
            return .error(message: "Rates unavailable")
        } catch {
            // r85: a bitwise/base line TokenExpr cannot type joins the
            // exact engine (weak trigger only — strong lines were
            // owned above and never reach this fallback).
            if let r85 = r85TokenPass(line: line, markerPos: markerPos, docStart: docStart,
                                      tokenStates: tokenStates, env: env, geo: geo,
                                      context: context, decimalPlaces: decimalPlaces,
                                      weakOnly: true) {
                return r85
            }
            return .error(message: "Invalid expression")
        }
    }

    // r57/r58: the same shared inline-total SECTION accumulator
    // `evaluateSheet` uses — one O(n) top-down pass. Token lines
    // resolve normally first (a token-derived scalar contributes like
    // any row of its section); a total command resolves against its
    // section, resets it, and enters the memo BEFORE later references
    // resolve, so tokens on a total stay live and forward references
    // still break. The command never mutates the environment.
    // Package 7: ONE shared aggregate state (legacy totals + subtotals
    // + the grand list) fed by the same top-down pass.
    var aggregate = SheetAggregateState()
    var tagAggregates = TagAggregateState()
    // Package 7: the explicit random epoch (fresh ephemeral store when
    // the caller has none) and the dynamic source rows whose results
    // must never be tokenized.
    let random = random ?? RandomEvaluationContext(sheetID: nil)
    var dynamicIndices = Set<Int>()
    /// Package 7: names whose current value depends on rand.
    var dynamicNames = Set<String>()
    var out: [SheetLine] = []
    for i in 0..<lines.count {
        let analysis = SheetLineAnalysis.parse(lines[i])
        let result: LineResult
        var isTotalRow = false
        var metadata: SheetLineMetadata = .ordinary
        var isDynamicRow = false
        // Package 7 (bounded totals): evaluator parity — a completed
        // logical row that is NOT a boundary and NOT a recognized
        // legacy total occupies exactly ONE legacy-section history slot
        // (ineligible rows take a nil-contribution slot, so
        // `total last N` counts logical lines).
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
        case .totalCommand where !LineBudget.accepts(lines[i]),
             .expression where !LineBudget.accepts(lines[i]):
            // Too long or too deep to evaluate on the main thread's stack:
            // the row is prose, and its neighbours are unaffected.
            result = .skip
        case .totalCommand, .expression:
            let work = analysis.evaluationProjection
            random.beginLine(lineIDs.indices.contains(i)
                             ? lineIDs[i].uuidString : "\(i + 1)")
            if let tagCommand = TagAggregateLane.parse(analysis) {
                let resolved = tagAggregates.resolve(tagCommand, decimalPlaces: decimalPlaces)
                result = resolved.result
                metadata = .tagAggregate
                isTotalRow = true
                isDynamicRow = resolved.isDynamic
                isDerivedRow = true
            } else if work.contains(String(answerTokenMarker)) {
                let tokenResult = evalTokenLine(work, i,
                                                docOffsets[i] + analysis.projectionOffset,
                                                random)
                result = tokenResult
                // Package 7: a token expression is dynamic when it
                // executed rand itself or references a dynamic name.
                let consumed = random.didConsumeRandom
                let referencedDynamic = NamedValues.matches(in: work, env: env)
                    .contains { dynamicNames.contains($0.entry.display) }
                if consumed || referencedDynamic {
                    isDynamicRow = true
                    metadata = .dynamic
                    if let lhs = assignmentLHSName(work) { dynamicNames.insert(lhs) }
                }
                // A token used inside a genuine expression is eligible; a
                // bare-token-only row is not (checked source-aware).
                let eligible = SheetAggregateState.contribution(of: tokenResult,
                                                                projection: work)
                tagAggregates.observe(tags: analysis.tags, value: eligible,
                                      isDynamic: isDynamicRow)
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
                if isDynamicRow {
                    if case .namedSubtotal(let name, _) = command { dynamicNames.insert(name) }
                    if case .namedGrandTotal(let name) = command { dynamicNames.insert(name) }
                }
            } else {
                let plainResult = plainLine(work)
                result = plainResult
                let consumed = random.didConsumeRandom
                let referencedDynamic = NamedValues.matches(in: work, env: env)
                    .contains { dynamicNames.contains($0.entry.display) }
                if consumed || referencedDynamic {
                    isDynamicRow = true
                    metadata = .dynamic
                    if let lhs = assignmentLHSName(work) { dynamicNames.insert(lhs) }
                }
                let eligible = SheetAggregateState.contribution(of: plainResult,
                                                                projection: work)
                tagAggregates.observe(tags: analysis.tags, value: eligible,
                                      isDynamic: isDynamicRow)
            }
        }
        // ONE observation per completed logical row — the exact
        // evaluator symmetry (boundaries and legacy totals reset
        // instead of taking a slot; derived rows take a nil one).
        if occupiesLegacySlot {
            aggregate.observe(result: result,
                              projection: analysis.evaluationProjection,
                              isDerived: isDerivedRow, isDynamic: isDynamicRow)
        }
        if isDynamicRow { dynamicIndices.insert(i) }
        memo[i] = result
        out.append(SheetLine(sourceLineIndex: i, result: result,
                             isTotal: isTotalRow, metadata: metadata,
                             isDynamic: isDynamicRow))
    }
    let tokens = tokenStates.keys.sorted().map { TokenResolution(location: $0, state: tokenStates[$0]!) }
    return (out, tokens)
}

private func isValidReferenceIdentifier(_ name: String) -> Bool {
    isValidIdentifier(name)
}

/// r47: replaces the k-th U+FFFC marker (line order) with the
/// collision-proof placeholder `namePlaceholder(k)` so a unitless
/// token line can route through the ONE shared strict engine. Markers
/// are never rewritten in place — the sheet content, lineIDs and
/// reference geometry stay untouched; this is an evaluation-copy only.
private func replacingTokenMarkers(_ line: String) -> String {
    var out = ""
    var k = 0
    for ch in line {
        if ch == answerTokenMarker {
            out += namePlaceholder(k)
            k += 1
        } else {
            out.append(ch)
        }
    }
    return out
}

/// r82: the typed boolean route for token lines. The evaluation copy
/// swaps every marker for its collision-proof placeholder (the sheet
/// content is never rewritten), then runs the ONE shared typed engine
/// over the caller's typed table (scalar tokens -> numbers, boolean
/// tokens -> booleans, unit/money tokens absent). The result is a
/// scalar or a REAL boolean — arithmetic on a boolean token, mixed
/// equality and money coercion all throw, and the caller maps that to
/// the deterministic hidden error.
private func typedBoolResult(text: String,
                             variables: [String: TypedScalar],
                             decimalPlaces: Int,
                             context: NumberFormatContext) throws -> LineResult {
    let expr = replacingTokenMarkers(text)
    let v = try evaluateTypedExpression(expr, variables: variables, context: context)
    switch v {
    case .number(let n, let kind):
        guard n.isFinite else { throw ParseError.nonFiniteResult }
        return LineResult.number(value: roundResult(n, decimalPlaces: decimalPlaces),
                                 unit: nil, kind: kind, fraction: nil)
    case .bool(let b):
        return .boolean(value: b)
    }
}

// MARK: - Quantity expression parser

/// One evaluated operand of a token expression.
/// Linked duration magnitudes in calendar date arithmetic: `today + <token>
/// days`.
///
/// A linked answer is a live quantity, so it must work exactly like the typed
/// integer in the SAME duration slot. The bridge builds an evaluation-only
/// copy with each participating marker replaced by its canonical integer text
/// and hands that copy to `DateArithmetic.detect` — the ONE date parser — with
/// the sheet's captured `now` and `calendar`, so the Gregorian component
/// arithmetic and every bound are shared by construction. The document,
/// reference sidecars and token states are never touched.
///
/// Returns nil when the line is not this shape (so the caller's other routes
/// still run); otherwise the date result or the generic invalid-expression
/// error, mirroring the ordinary evaluator's own mapping.
private func linkedDateArithmeticResult(
    line: String,
    markerPositions: [Int],
    quantities: [Qty?],
    now: Date,
    calendar: Calendar
) -> LineResult? {
    guard !markerPositions.isEmpty, markerPositions.count == quantities.count else {
        return nil
    }
    // 1. Structural probe: the line must already be DATE-SHAPED once each
    //    marker stands in as a plain integer. `0` keeps the token count and
    //    the pairing intact, so a line that is not date arithmetic at all
    //    (any ordinary token expression) reports `.none` and is left alone.
    let probe = substitutingMarkers(markerPositions, in: line) { _ in "0" }
    guard case .none = DateArithmetic.detect(line: probe, now: now, calendar: calendar) else {
        return linkedDateShapeResult(line: line,
                                     markerPositions: markerPositions,
                                     quantities: quantities,
                                     now: now,
                                     calendar: calendar)
    }
    return nil
}

/// Claims a date-shaped line: every marker must be a standalone duration
/// MAGNITUDE (a whitespace-delimited token immediately followed by one of
/// `DateArithmetic.durationWords`) whose quantity is a plain, finite, unitless,
/// boolean-free, fraction-free exact integer. Anything else is the same
/// generic error the ordinary evaluator produces for that date shape — never a
/// silent coercion, and never a fall-through into numeric token algebra.
private func linkedDateShapeResult(
    line: String,
    markerPositions: [Int],
    quantities: [Qty?],
    now: Date,
    calendar: Calendar
) -> LineResult? {
    let ns = line as NSString
    var integers: [Int64] = []
    integers.reserveCapacity(markerPositions.count)
    for (k, pos) in markerPositions.enumerated() {
        guard markerIsDurationMagnitude(ns: ns, markerAt: pos),
              let q = quantities[k],
              q.boolValue == nil,
              q.unit == nil,
              q.kind == .plain,
              q.fraction == nil,
              q.v.isFinite,
              let integer = exactLinkedInt64(q.v) else {
            return .error(message: "Invalid expression")
        }
        integers.append(integer)
    }
    // 2. Canonical substitution, applied from the END so the earlier UTF-16
    //    offsets stay valid. `String(Int64)` is locale-independent, never
    //    grouped and never rounded: the parser sees the full resolved value.
    let candidate = substitutingMarkers(markerPositions, in: line) { k in
        String(integers[k])
    }
    // 3. The authoritative parser decides, with the sheet's own context.
    switch DateArithmetic.detect(line: candidate, now: now, calendar: calendar) {
    case .value(let v):
        return .date(year: v.year, month: v.month, day: v.day, showYear: v.showYear)
    case .malformed, .none:
        return .error(message: "Invalid expression")
    }
}

/// True when the marker at `markerAt` is a standalone whitespace-delimited
/// token immediately followed by a bounded duration word — the only slot this
/// bridge supports (it never invents tokenized date-prefix grammar).
private func markerIsDurationMagnitude(ns: NSString, markerAt: Int) -> Bool {
    // Preceded by the start of the line or whitespace, so the marker is its
    // own token and never glued to a word or to a sign character.
    if markerAt > 0 {
        let before = ns.substring(with: NSRange(location: markerAt - 1, length: 1))
        guard before == " " || before == "\t" else { return false }
    }
    guard markerAt < ns.length else { return false }
    let after = ns.substring(from: markerAt + 1)
    let parts = after.split(whereSeparator: { $0 == " " || $0 == "\t" })
    guard let first = parts.first else { return false }
    return DateArithmetic.durationWords[String(first).lowercased()] != nil
}

/// Replaces markers with generated text, walking from the END so earlier
/// UTF-16 offsets stay valid.
private func substitutingMarkers(_ markers: [Int],
                                 in line: String,
                                 _ text: (Int) -> String) -> String {
    let result = NSMutableString(string: line)
    for (k, pos) in markers.enumerated().reversed() {
        result.replaceCharacters(in: NSRange(location: pos, length: 1), with: text(k))
    }
    return result as String
}

/// The exact `Int64` a quantity represents, or nil when it is not an exact
/// integer (including outside the representable range).
private func exactLinkedInt64(_ v: Double) -> Int64? {
    guard v.rounded() == v,
          v >= -9_223_372_036_854_775_808.0, v < 9_223_372_036_854_775_808.0 else {
        return nil
    }
    return Int64(v)
}

struct Qty: Equatable {
    var v: Double
    var unit: String?
    /// r83: the semantic kind of the quantity. A percent-kind token
    /// is CONTEXTUAL in additive expressions (exactly like a `p%`
    /// literal: `200 + TOKEN` = 220 when TOKEN = 20%); multiplier and
    /// fraction kinds ride along for their kinded displays.
    var kind: NumericKind = .plain
    /// r83: the reduced rational of a fraction-kind quantity.
    var fraction: Rational? = nil
    /// r82: non-nil when the token is a BOOLEAN quantity — `v` is
    /// unused (0) and the token can never join unit algebra; it
    /// participates only in the typed boolean engine.
    var boolValue: Bool? = nil
}

/// r83: the grammar shape of a token quantity's kind — a percent-kind
/// token is a percent-ish magnitude in the phrase gates (`TOKEN of
/// 200` works for a 20% token), a fraction-kind token a fraction, a
/// multiplier-kind token a multiplier.
func shapeForTokenKind(_ kind: NumericKind) -> OperandShape {
    switch kind {
    case .percent: return .percent
    case .multiplier: return .multiplier
    case .fraction: return .fraction
    case .duration: return .plain
    case .timespan: return .plain
    case .timecodeSeconds: return .plain
    case .plain: return .plain
    }
}

/// Recursive-descent evaluator for a line containing one or more
/// reference tokens. Plain runs (numbers, variables, parentheses) are
/// evaluated with the SHARED expression parser — tokenizer, precedence
/// and variable semantics are never duplicated. Tokens participate as
/// quantities with strict unit rules:
/// - `×` / `÷`: at most one side may carry a unit (a same-unit ÷ yields
///   a unitless ratio);
/// - `+` / `−`: both sides unitless or the SAME quantity unit
///   (case-insensitive label or same measurement dimension);
/// - every other combination is a hidden generic error.
/// Non-finite intermediates are rejected like everywhere else.
enum TokenExpr {
    enum ExprError: Error {
        case invalid
        case incompatibleUnits
        case divisionByZero
        /// A cross-currency pair the supplied table cannot convert —
        /// surfaced as the explicit `Rates unavailable` state.
        case ratesUnavailable
    }

    static func evaluate(_ line: String,
                         markerQuantities: [Int: Qty],
                         vars: [String: Double],
                         context: NumberFormatContext = .legacy,
                         rates: Rates = Rates(),
                         unitContext: UnitContext = .builtIns) throws -> Qty {
        let ns = line as NSString
        var i = 0

        func skipWS() {
            while i < ns.length {
                let c = ns.character(at: i)
                if c == 0x20 || c == 0x09 { i += 1 } else { break }
            }
        }
        func nextChar() -> UInt16? {
            skipWS()
            return i < ns.length ? ns.character(at: i) : nil
        }

        // A quantity plus its contextual-percentage flag: only a
        // postfix `p%` is a pure percentage (a fraction of the base in
        // additive/subtractive context); anything combined is scalar.
        struct PE: Equatable {
            var q: Qty
            var purePercent: Bool
        }

        func parseAdditive() throws -> PE {
            var left = try parseMultiplicative()
            while let c = nextChar() {
                if c == 0x2B {
                    i += 1
                    let r = try parseMultiplicative()
                    left = try combine(left, r, "+")
                } else if c == 0x2D {
                    i += 1
                    let r = try parseMultiplicative()
                    left = try combine(left, r, "-")
                } else {
                    break
                }
            }
            return left
        }

        func parseMultiplicative() throws -> PE {
            var left = try parsePrimary()
            while let c = nextChar() {
                if c == 0x00D7 || c == 0x2A { // × and *
                    i += 1
                    let r = try parsePrimary()
                    left = try combine(left, r, "*")
                } else if c == 0x2F || c == 0x00F7 { // / and ÷
                    i += 1
                    let r = try parsePrimary()
                    left = try combine(left, r, "/")
                } else {
                    break
                }
            }
            return left
        }

        func parsePrimary() throws -> PE {
            // Unary sign applies to a token or a plain operand alike.
            if let c = nextChar(), c == 0x2B || c == 0x2D {
                let sign: Double = (c == 0x2B) ? 1 : -1
                i += 1
                let v = try parsePrimary()
                let r = v.q.v * sign
                guard r.isFinite else { throw ExprError.incompatibleUnits }
                return PE(q: Qty(v: r, unit: v.q.unit), purePercent: false)
            }
            // A reference token. r83: a percent-kind token is
            // CONTEXTUAL in additive expressions exactly like a `p%`
            // literal (`200 + TOKEN` = 220 when TOKEN = 20%).
            skipWS()
            if i < ns.length, ns.character(at: i) == answerTokenMarkerUTF16 {
                let pos = i
                i += 1
                guard let q = markerQuantities[pos] else { throw ExprError.invalid }
                return PE(q: q, purePercent: q.kind == .percent)
            }
            guard let c = nextChar() else { throw ExprError.invalid }
            if c == 0x28 { // '('
                i += 1
                let v = try parseAdditive()
                guard let closing = nextChar(), closing == 0x29 else { throw ExprError.invalid }
                i += 1
                return v
            }
            // A currency literal: ANY shared-table marker (bare symbols
            // `$`/`€`/`₹`/…, letter forms `CA$`/`R$`/`Rp`/`zł`/`Kč`)
            // glued in FRONT of the amount — the same shared
            // marker/amount grammar the money pipeline uses.
            if prefixMarkerStarts(at: i) {
                let code = try parsePrefixMarker()
                let value = try parseAmount()
                return PE(q: Qty(v: value, unit: code), purePercent: false)
            }
            if isDigit16(c) || c == 0x2E {
                // A fixed-duration literal (`1 h 30 min`, `1h45min`,
                // `500ms`) is ONE primary, scanned through the SAME shared
                // semantic core the line scanner uses — so a compound
                // duration works inside a reference expression and groups
                // before multiplication.
                if let duration = durationLiteralAhead() {
                    return PE(q: duration, purePercent: false)
                }
                let n = try parseAmount()
                var v = n
                var pct = 0
                while let p = nextChar(), p == 0x25 {
                    i += 1
                    v /= 100
                    pct += 1
                }
                guard v.isFinite else { throw ExprError.incompatibleUnits }
                // r83: the multiplier suffix `1.5x` (no letter/digit
                // after it — `1.5xy` is a variable, not a factor).
                if pct == 0, let p = nextChar(), (p == 0x78 || p == 0x58) {
                    let j = i + 1
                    if j >= ns.length
                        || !(isLetter16(ns.character(at: j)) || isDigit16(ns.character(at: j))) {
                        i = j
                        return PE(q: Qty(v: v, unit: nil, kind: .multiplier), purePercent: false)
                    }
                }
                // Postfix marker: `240$`, `2.5K$`, `100zł` — a
                // shared-table marker glued right after the amount (no
                // digit after it, `45$5` is not a marker) carries the
                // currency unit.
                if pct == 0, let code = parsePostfixMarker() {
                    return PE(q: Qty(v: v, unit: code), purePercent: false)
                }
                // Spaced case-insensitive ISO annotation: `500 usd`
                // (the same spaced postfix form the money grammar
                // accepts; no concatenated form is invented).
                if pct == 0, let code = parseISOAnnotation() {
                    return PE(q: Qty(v: v, unit: code), purePercent: false)
                }
                return PE(q: Qty(v: v, unit: nil,
                                 kind: pct > 0 ? .percent : .plain),
                          purePercent: pct > 0)
            }
            if isLetter16(c) || c == 0x5F {
                var j = i
                while j < ns.length,
                      isLetter16(ns.character(at: j)) || isDigit16(ns.character(at: j))
                      || ns.character(at: j) == 0x5F {
                    j += 1
                }
                let word = ns.substring(with: NSRange(location: i, length: j - i))
                i = j
                guard let val = vars[word], val.isFinite else { throw ExprError.invalid }
                var v = val
                var pct = 0
                while let p = nextChar(), p == 0x25 {
                    i += 1
                    v /= 100
                    pct += 1
                }
                return PE(q: Qty(v: v, unit: nil), purePercent: pct > 0)
            }
            throw ExprError.invalid
        }

        /// The marker starting exactly at `idx` — a lookup against
        /// CurrencyPresentation's shared marker metadata at the current
        /// UTF-16 position (longest-first, so `CN¥` never degrades to
        /// `¥` and `Rp` never to a bare letter).
        func markerAt(_ idx: Int) -> String? {
            for m in tokenMarkerTable {
                let len = (m as NSString).length
                if idx + len <= ns.length,
                   ns.substring(with: NSRange(location: idx, length: len)) == m {
                    return m
                }
            }
            return nil
        }

        /// Whether `i` starts a PREFIX currency marker: a shared-table
        /// marker glued in front of a number/decimal point, preceded by
        /// a non-alphanumeric (a doubled `$$` is never a marker).
        func prefixMarkerStarts(at idx: Int) -> Bool {
            guard let marker = markerAt(idx) else { return false }
            let end = idx + (marker as NSString).length
            guard end < ns.length else { return false }
            let after = ns.character(at: end)
            guard (0x30...0x39).contains(after) || after == 0x2E else { return false }
            guard idx > 0 else { return true }
            let before = ns.character(at: idx - 1)
            guard !(0x30...0x39).contains(before), before != 0x24,
                  !(0x41...0x5A).contains(before), !(0x61...0x7A).contains(before)
            else { return false }
            return true
        }

        /// Consumes the prefix marker at `i` and returns its ISO code.
        /// Throws when the shape is not a real marker.
        func parsePrefixMarker() throws -> String {
            guard let marker = markerAt(i) else { throw ExprError.invalid }
            guard let code = CurrencyPresentation.code(forMarker: marker) else {
                throw ExprError.invalid
            }
            i += (marker as NSString).length
            return code
        }

        /// A spaced ISO currency annotation right after an amount:
        /// whitespace, then three ASCII letters that are a supported
        /// fiat code (case-insensitive, boundary-safe). Returns the
        /// canonical uppercase code and consumes the code, leaving the
        /// caller's cursor after it.
        func parseISOAnnotation() -> String? {
            let save = i
            skipWS()
            guard i < ns.length, ns.character(at: i) != 0x2F else { i = save; return nil }
            let start = i
            var j = i
            while j < ns.length, isLetter16(ns.character(at: j)) { j += 1 }
            guard j - start == 3 else { i = save; return nil }
            if j < ns.length {
                let after = ns.character(at: j)
                if isLetter16(after) || isDigit16(after) || after == 0x5F {
                    i = save
                    return nil
                }
            }
            let raw = ns.substring(with: NSRange(location: start, length: 3))
            guard let code = CurrencyAnnotations.canonicalCode(raw) else { i = save; return nil }
            i = j
            return code
        }

        /// Postfix marker at `i`: a shared-table marker glued right
        /// after an amount — preceded by a digit or a compact
        /// `k`/`m`/`K`/`M` suffix (itself preceded by a digit/`.`), and
        /// NOT followed by a digit (`45$5` is not a marker); letter
        /// markers additionally never end an alphanumeric run
        /// (`100Rpm` is not a marker).
        func parsePostfixMarker() -> String? {
            guard let marker = markerAt(i), i > 0 else { return nil }
            let len = (marker as NSString).length
            let before = ns.character(at: i - 1)
            let beforeIsDigit = (0x30...0x39).contains(before)
            var beforeIsSuffix = false
            if before == 0x6B || before == 0x6D || before == 0x4B || before == 0x4D, i >= 2 {
                let b = ns.character(at: i - 2)
                beforeIsSuffix = (0x30...0x39).contains(b) || b == 0x2E
            }
            guard beforeIsDigit || beforeIsSuffix else { return nil }
            let after = i + len < ns.length ? ns.character(at: i + len) : 0
            guard !(0x30...0x39).contains(after) else { return nil }
            if marker.first!.isLetter,
               (0x41...0x5A).contains(after) || (0x61...0x7A).contains(after) {
                return nil
            }
            guard let code = CurrencyPresentation.code(forMarker: marker) else { return nil }
            i += len
            return code
        }

        /// One amount literal: digits with optional GROUPING commas and
        /// at most one decimal point, plus the shared compact suffixes
        /// (`k`/`K` ×1000, `m`/`M` ×1,000,000). Advances `i`.
        func parseAmount() throws -> Double {
            let start = i
            var j = i
            var hasDecimal = false
            func threeGroup(_ k: Int) -> Bool {
                guard j + 3 < ns.length || true else { return false }
                guard k + 3 <= ns.length else { return false }
                guard isDigit16(ns.character(at: k + 1)),
                      isDigit16(ns.character(at: k + 2)),
                      isDigit16(ns.character(at: k + 3)) else { return false }
                if k + 4 < ns.length, isDigit16(ns.character(at: k + 4)) { return false }
                return true
            }
            // The context's own grouping glyphs, in strictly well-formed
            // groups only (`.` and `,` keep their dedicated rules below).
            let groupGlyphs = context.legacy ? [] : ([context.groupingSeparator]
                + context.inputGroupingSeparators).filter { $0 != "." && $0 != "," && !$0.isEmpty }
            var groupDots: [Int] = []
            let groupUnits = Set(groupGlyphs.compactMap(\.utf16.first))
            while j < ns.length {
                let c = ns.character(at: j)
                if isDigit16(c) {
                    j += 1
                } else if j > start, !hasDecimal, groupUnits.contains(c), threeGroup(j) {
                    j += 4
                } else if c == 0x2E {
                    if hasDecimal { break }
                    // r73: in decimal-comma modes a dot run of EXACTLY
                    // three digits is a group separator (dropped);
                    // otherwise the dot is the decimal point — the same
                    // documented rule as the line normalizer.
                    if context.decimalComma, threeGroup(j) {
                        groupDots.append(j - start)
                        j += 4
                    } else {
                        hasDecimal = true
                        j += 1
                    }
                } else if c == 0x2C, j + 1 < ns.length, isDigit16(ns.character(at: j + 1)) {
                    // Dot modes: grouping comma (dropped below). Decimal
                    // comma modes: the decimal point (canonicalized to
                    // a dot below); two decimals end the literal.
                    if hasDecimal { break }
                    if context.decimalComma { hasDecimal = true }
                    j += 1
                } else {
                    break
                }
            }
            guard j > start else { throw ExprError.invalid }
            var text = ns.substring(with: NSRange(location: start, length: j - start))
            for at in groupDots.reversed() {
                text = (text as NSString).replacingCharacters(in: NSRange(location: at, length: 1), with: "")
            }
            for glyph in groupGlyphs { text = text.replacingOccurrences(of: glyph, with: "") }
            // Canonicalize: grouping commas (dot modes) / dropped group
            // dots leave only digits and the single decimal point; any
            // remaining comma is the decimal comma -> dot.
            if context.decimalComma {
                text = text.replacingOccurrences(of: ",", with: ".")
            } else {
                text = text.replacingOccurrences(of: ",", with: "")
            }
            // Scientific notation, ending at a word boundary (`1e3`).
            if j < ns.length, ns.character(at: j) == 0x65 || ns.character(at: j) == 0x45 {
                var k = j + 1
                if k < ns.length, ns.character(at: k) == 0x2B || ns.character(at: k) == 0x2D { k += 1 }
                let digits = k
                while k < ns.length, isDigit16(ns.character(at: k)) { k += 1 }
                if k > digits, k >= ns.length || !isLetter16(ns.character(at: k)) {
                    text += ns.substring(with: NSRange(location: j, length: k - j))
                    j = k
                }
            }
            guard let n = Double(text), n.isFinite else { throw ExprError.invalid }
            i = j
            // Compact magnitude suffix (k/m/M), standalone word only.
            if j < ns.length {
                let sfx = ns.character(at: j)
                let mult: Double?
                if sfx == 0x6B || sfx == 0x4B { mult = 1_000 }
                else if sfx == 0x6D || sfx == 0x4D { mult = 1_000_000 }
                else { mult = nil }
                if let mult,
                   j + 1 >= ns.length
                       || !(isLetter16(ns.character(at: j + 1)) || isDigit16(ns.character(at: j + 1))) {
                    i = j + 1
                    let v = n * mult
                    guard v.isFinite else { throw ExprError.incompatibleUnits }
                    return v
                }
            }
            return n
        }

        /// The fixed-duration literal starting at the current position, or
        /// nil. Only the ITERATION over the UTF-16 text lives here; what the
        /// components mean (whitelist, fixed-unit validation, summation,
        /// display unit, presentation marker) comes from `DurationLiteral`.
        func durationLiteralAhead() -> Qty? {
            var k = i
            var pairs: [(value: Double, component: DurationComponent)] = []
            var glued = false
            var consumed = k
            while k < ns.length {
                var text = ""
                var hasDigits = false
                var hasDecimal = false
                while k < ns.length {
                    let c = ns.character(at: k)
                    if isDigit16(c) {
                        text.append(Character(UnicodeScalar(c)!))
                        hasDigits = true
                        k += 1
                    } else if c == 0x2E, !hasDecimal {
                        hasDecimal = true
                        text.append(".")
                        k += 1
                    } else {
                        break
                    }
                }
                guard hasDigits, let value = Double(text), value.isFinite else { break }
                var component: DurationComponent?
                var end = k
                if k < ns.length, isLetter16(ns.character(at: k)) {
                    let rest = ns.substring(from: k)
                    if let (c, idx) = DurationLiteral.chainGluedComponent(
                        rest, from: rest.startIndex, chainHasComponent: !pairs.isEmpty) {
                        component = c
                        end = k + rest.distance(from: rest.startIndex, to: idx)
                        glued = true
                    }
                }
                if component == nil, k < ns.length, ns.character(at: k) == 0x20 {
                    var w = k + 1
                    var word = ""
                    while w < ns.length, isLetter16(ns.character(at: w)) {
                        word.append(Character(UnicodeScalar(ns.character(at: w))!))
                        w += 1
                    }
                    if let c = DurationLiteral.component(forWord: word) {
                        component = c
                        end = w
                    }
                }
                guard let component else { break }
                pairs.append((value, component))
                consumed = end
                k = end
                var j = k
                while j < ns.length, ns.character(at: j) == 0x20 || ns.character(at: j) == 0x09 {
                    j += 1
                }
                if j < ns.length, isDigit16(ns.character(at: j)) {
                    k = j
                } else {
                    break
                }
            }
            // A lone spaced component (`30 min`) is a valid OPERAND here:
            // the reference parser has no other unit-literal support, and
            // the duration KIND still comes from the token side.
            guard let q = DurationLiteral.quantity(pairs, glued: glued,
                                                   unitContext: unitContext,
                                                   singleComponentAllowed: true) else {
                return nil
            }
            i = consumed
            return Qty(v: q.value, unit: q.display.label,
                       kind: (glued || pairs.count >= 2) ? .duration : .plain)
        }

        /// The result kind for an operation that KEEPS a unit: a duration
        /// stays a duration only while the unit really is a fixed duration
        /// label (a rate or a compound unit never inherits it).
        func keptKind(_ unit: String?, _ operands: NumericKind...) -> NumericKind {
            guard DurationLiteral.isDurationLabel(unit),
                  operands.contains(.duration) else { return .plain }
            return .duration
        }

        func combine(_ a: PE, _ b: PE, _ op: String) throws -> PE {
            let aq = a.q
            let bq = b.q
            switch op {
            case "+", "-":
                // r83: semantic percent rules — the SAME rules as the
                // line engine. PERCENT MODE: the accumulated side is a
                // percent (or the right side is not) — every operand
                // adds its RAW ratio (`T1 + T2` = 30%, `10% + 100` =
                // 100.1): the result stays a percent. CONTEXTUAL:
                // the accumulated side is plain/multiplier and the
                // RIGHT operand is a percent — a fraction of the
                // accumulated base (`200 + TOKEN` = 220), the result
                // keeps the accumulated kind.
                if aq.kind == .percent || bq.kind == .percent {
                    if aq.kind == .percent || bq.kind != .percent {
                        let v = (op == "+") ? aq.v + bq.v : aq.v - bq.v
                        guard v.isFinite else { throw ExprError.incompatibleUnits }
                        return PE(q: Qty(v: v, unit: aq.unit, kind: .percent),
                                  purePercent: true)
                    }
                    let v = (op == "+")
                        ? aq.v + aq.v * bq.v
                        : aq.v - aq.v * bq.v
                    guard v.isFinite else { throw ExprError.incompatibleUnits }
                    return PE(q: Qty(v: v, unit: aq.unit, kind: aq.kind),
                              purePercent: false)
                }
                if aq.unit == nil && bq.unit == nil {
                    let v = (op == "+") ? aq.v + bq.v : aq.v - bq.v
                    guard v.isFinite else { throw ExprError.incompatibleUnits }
                    return PE(q: Qty(v: v, unit: nil), purePercent: false)
                }
                guard let ua = aq.unit, let ub = bq.unit, sameQuantityUnit(ua, ub) else {
                    throw ExprError.incompatibleUnits
                }
                // Currency + / - currency: the accumulated LHS is the
                // ANCHOR (first operand in evaluation order) and the
                // RHS converts through the supplied table. A missing
                // pair is the explicit unavailable state, never a
                // silent same-number assumption.
                let vb: Double
                if isCurrencyCode(ua), isCurrencyCode(ub) {
                    guard let conv = convertCurrencyValue(bq.v, from: ub, to: ua,
                                                          rates: rates) else {
                        throw ExprError.ratesUnavailable
                    }
                    vb = conv
                } else {
                    guard let conv = convertQuantityUnit(bq.v, fromLabel: ub, toLabel: ua,
                                                         context: unitContext) else {
                        throw ExprError.incompatibleUnits
                    }
                    vb = conv
                }
                let v = (op == "+") ? aq.v + vb : aq.v - vb
                guard v.isFinite else { throw ExprError.incompatibleUnits }
                // A duration operand keeps its natural presentation through
                // time arithmetic; any other unit stays plain.
                return PE(q: Qty(v: v, unit: ua,
                                 kind: keptKind(ua, aq.kind, bq.kind)),
                          purePercent: false)
            case "*":
                if aq.unit == nil && bq.unit == nil {
                    let v = aq.v * bq.v
                    guard v.isFinite else { throw ExprError.incompatibleUnits }
                    return PE(q: Qty(v: v, unit: nil), purePercent: false)
                }
                if let ua = aq.unit, bq.unit == nil {
                    let v = aq.v * bq.v
                    guard v.isFinite else { throw ExprError.incompatibleUnits }
                    return PE(q: Qty(v: v, unit: ua,
                                     kind: keptKind(ua, aq.kind, bq.kind)),
                              purePercent: false)
                }
                if aq.unit == nil, let ub = bq.unit {
                    let v = aq.v * bq.v
                    guard v.isFinite else { throw ExprError.incompatibleUnits }
                    return PE(q: Qty(v: v, unit: ub,
                                     kind: keptKind(ub, aq.kind, bq.kind)),
                              purePercent: false)
                }
                throw ExprError.incompatibleUnits
            case "/":
                if aq.unit == nil && bq.unit == nil {
                    guard bq.v != 0 else { throw ExprError.divisionByZero }
                    let v = aq.v / bq.v
                    guard v.isFinite else { throw ExprError.incompatibleUnits }
                    return PE(q: Qty(v: v, unit: nil), purePercent: false)
                }
                if let ua = aq.unit, bq.unit == nil {
                    guard bq.v != 0 else { throw ExprError.divisionByZero }
                    let v = aq.v / bq.v
                    guard v.isFinite else { throw ExprError.incompatibleUnits }
                    return PE(q: Qty(v: v, unit: ua,
                                     kind: keptKind(ua, aq.kind, bq.kind)),
                              purePercent: false)
                }
                if aq.unit == nil, bq.unit != nil {
                    // A unitless scalar over a quantity is not a safe
                    // inverse here: hidden generic error.
                    throw ExprError.incompatibleUnits
                }
                if let ua = aq.unit, let ub = bq.unit, sameQuantityUnit(ua, ub, context: unitContext) {
                    // Same-unit ratio: unitless.
                    guard let bb = convertQuantityUnit(bq.v, fromLabel: ub, toLabel: ua,
                                                       context: unitContext), bb != 0 else {
                        throw ExprError.divisionByZero
                    }
                    let v = aq.v / bb
                    guard v.isFinite else { throw ExprError.incompatibleUnits }
                    return PE(q: Qty(v: v, unit: nil), purePercent: false)
                }
                throw ExprError.incompatibleUnits
            default:
                throw ExprError.invalid
            }
        }

        let result = try parseAdditive()
        skipWS()
        guard i == ns.length else { throw ExprError.invalid }
        return result.q
    }

    private static func isDigit16(_ c: UInt16) -> Bool {
        (0x30...0x39).contains(c)
    }
    private static func isLetter16(_ c: UInt16) -> Bool {
        (0x41...0x5A).contains(c) || (0x61...0x7A).contains(c)
    }
}

/// Converts a currency amount through the supplied table. Nil when the
/// pair is missing or the result is not finite — the caller surfaces the
/// explicit `Rates unavailable` state, never a fabricated rate.
func convertCurrencyValue(_ value: Double, from: String, to: String,
                          rates: Rates) -> Double? {
    if from.caseInsensitiveCompare(to) == .orderedSame { return value }
    guard let r = rates.rate(from: from.uppercased(), to: to.uppercased()),
          r.isFinite else { return nil }
    let v = value * r
    return v.isFinite ? v : nil
}

/// The shared currency marker table (one file-scope copy,
/// longest-first) used by the token expression parser.
private let tokenMarkerTable = CurrencyPresentation.orderedMarkers


// MARK: - r85: exact integer / geo token passes

/// r85: the token-line routes the exact engines own.
///
/// STRONG pass (weakOnly = false): the line carries a radix literal,
/// a base phrase, a base function, a bitwise glyph or `xor` — markers
/// become collision-proof placeholders feeding `IntegerEngine` with
/// the tokens' EXACT Int64 values (never a Double as truth); or the
/// line is a `distance between` geo query whose endpoints are
/// coordinate tokens (plus plain places/coordinate pairs resolved
/// through the shared geo context).
///
/// WEAK pass (weakOnly = true): a word `and`/`or` line whose boolean
/// route failed — the exact engine takes it when its weak trigger
/// holds. A base/location marker in a shape neither engine owns
/// returns nil and the line keeps the ordinary token outcome.
private func r85TokenPass(
    line: String,
    markerPos: [Int],
    docStart: Int,
    tokenStates: [Int: TokenResolution.State],
    env: TypedEnv,
    geo: GeoContext,
    context: NumberFormatContext,
    decimalPlaces: Int,
    weakOnly: Bool = false
) -> LineResult? {
    // The geo distance pass needs no integer content — it owns its
    // shape independently of the integer triggers.
    if let g = r85TokenGeoDistance(line: line, markerPos: markerPos, docStart: docStart,
                                   tokenStates: tokenStates, env: env, geo: geo,
                                   context: context, decimalPlaces: decimalPlaces) {
        return g
    }
    let strong = IntegerLane.hasStrongTrigger(line, env: env)
    if weakOnly {
        guard !strong, IntegerLane.hasWeakTrigger(line, env: env) else { return nil }
    } else {
        guard strong else { return nil }
    }
    // Replace each marker by its collision-proof placeholder and
    // gather the EXACT integer values (a non-integer marker in an
    // integer line invalidates the pass — the ordinary routes decide).
    var work = NSMutableString(string: line)
    var vars = IntegerLane.varTable(env)
    var varRadixes = IntegerLane.varRadixTable(env)
    var intTokens = 0
    for (k, pos) in markerPos.enumerated() {
        guard let st = tokenStates[docStart + pos] else { return nil }
        // A base/variable token contributes its EXACT Int64.
        if case .activeInteger(let v, let radix, _) = st {
            vars[namePlaceholder(k)] = .int(v)
            if radix != 10 { varRadixes[namePlaceholder(k)] = radix }
            intTokens += 1
            work.replaceCharacters(in: NSRange(location: pos, length: 1),
                                   with: namePlaceholder(k))
            continue
        }
        // A unitless whole-number token joins as an exact integer
        // (the exact lane is Int64 end-to-end; anything else
        // invalidates the pass and the ordinary routes decide).
        if case .active(let v, let unit, _) = st, unit == nil {
            guard let exact = exactLinkedInt64(v) else { return nil }
            vars[namePlaceholder(k)] = .int(exact)
            intTokens += 1
            work.replaceCharacters(in: NSRange(location: pos, length: 1),
                                   with: namePlaceholder(k))
            continue
        }
        return nil
    }
    guard intTokens > 0 || strong else { return nil }
    let normalized = normalizeExprCorrect((work as String).trimmingCharacters(in: .whitespaces),
                                          context: context)
    do {
        let r = try IntegerEngine.evaluate(normalized, vars: vars,
                                           varRadixes: varRadixes)
        switch r {
        case .integer(let v, let radix):
            return .integer(value: v, radix: radix)
        case .scalar(let d):
            guard d.isFinite else { return nil }
            return .number(value: roundResult(d, decimalPlaces: 10), unit: nil)
        case .boolean(let b):
            return .boolean(value: b)
        }
    } catch {
        return strong ? .error(message: "Invalid expression") : nil
    }
}

/// r85: `distance between <endpoint> and <endpoint>` where each
/// endpoint is a coordinate token, a plain place (resolved through
/// the shared geo context) or an explicit coordinate pair. A broken
/// or non-coordinate token, or an unresolvable place, is a visible
/// error; a still-loading place keeps the line quiet (skip).
private func r85TokenGeoDistance(
    line: String,
    markerPos: [Int],
    docStart: Int,
    tokenStates: [Int: TokenResolution.State],
    env: TypedEnv,
    geo: GeoContext,
    context: NumberFormatContext,
    decimalPlaces: Int
) -> LineResult? {
    guard !markerPos.isEmpty else { return nil }
    let nsLine = line as NSString
    let trimmed = line.trimmingCharacters(in: .whitespaces)
    let lower = trimmed.lowercased()
    guard lower.hasPrefix("distance between") else { return nil }
    let lineStart = (line as NSString).range(of: trimmed, options: [.literal]).location
    let restStart = lineStart + ("distance between" as NSString).length
    let rest = String(trimmed.dropFirst("distance between".count))
    let ns = rest as NSString
    var lo = 0
    var candidates: [Int] = []
    while true {
        let r = ns.range(of: " and ", options: [.caseInsensitive],
                         range: NSRange(location: lo, length: ns.length - lo))
        if r.location == NSNotFound { break }
        lo = r.location + 1
        candidates.append(r.location)
    }
    guard let last = candidates.last else { return nil }
    let rawA = String(ns.substring(to: last))
    let rawB = String(ns.substring(from: last + 5))
    let sideA = rawA.trimmingCharacters(in: .whitespaces)
    let sideB = rawB.trimmingCharacters(in: .whitespaces)
    guard !sideA.isEmpty, !sideB.isEmpty else { return nil }

    // A rest-coordinate `q` maps to the line position
    // `restStart + q`; side A spans rest [0..<last], side B the tail.
    func markerIn(raw: String, rawIsA: Bool) -> Int? {
        let base = rawIsA ? 0 : last + 5
        for pos in markerPos {
            let q = pos - restStart
            if q >= base {
                let rel = q - base
                if rel < raw.utf16.count { return pos }
            }
        }
        return nil
    }
    enum Res { case known(GeoCoordinate); case loading; case failed }
    func resolve(_ side: String, raw: String, rawIsA: Bool) -> Res {
        // Exactly one marker and nothing else: a coordinate token.
        if let m = markerIn(raw: raw, rawIsA: rawIsA) {
            let restAfterMarker = (raw as NSString)
                .replacingCharacters(in: NSRange(location: m - (rawIsA ? 0 : last + 5), length: 1), with: "")
            guard restAfterMarker.trimmingCharacters(in: .whitespaces).isEmpty else {
                return .failed // a token glued to words is not an endpoint
            }
            guard let st = tokenStates[docStart + m] else { return .failed }
            switch st {
            case .activeCoordinate(let c, _, _, _): return .known(c)
            case .broken: return .failed
            default: return .failed // numbers/booleans are not coordinates
            }
        }
        guard let e = GeoQueryParse.endpoint(side, context: context) else {
            return .failed
        }
        switch e {
        case .coordinate(let c): return .known(c)
        case .place(let key, _):
            if let snap = geo.snapshots[key], snap.isValid { return .known(snap.coordinate) }
            if geo.pendingKeys.contains(key) { return .loading }
            return .failed
        }
    }
    let ra = resolve(sideA, raw: rawA, rawIsA: true)
    let rb = resolve(sideB, raw: rawB, rawIsA: false)
    if case .failed = ra { return .error(message: geoUnavailableMessage) }
    if case .failed = rb { return .error(message: geoUnavailableMessage) }
    guard case .known(let ca) = ra, case .known(let cb) = rb else {
        return .skip
    }
    let d = Haversine.meters(between: ca, and: cb)
    if d >= 1000 {
        return .number(value: roundResult(d / 1000, decimalPlaces: max(decimalPlaces, 10)),
                       unit: "km")
    }
    return .number(value: roundResult(d, decimalPlaces: decimalPlaces), unit: "m")
}
