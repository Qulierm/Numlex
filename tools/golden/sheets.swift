import Foundation
@testable import NumlexCore

func sheetEnc(_ s: String) -> String {
    s.replacingOccurrences(of: "\\", with: "\\\\")
        .replacingOccurrences(of: "\n", with: "\\n")
        .replacingOccurrences(of: "\t", with: "\\t")
        .replacingOccurrences(of: "\r", with: "\\r")
}
func sheetDec(_ s: String) -> String {
    var out = ""
    var it = s.makeIterator()
    while let ch = it.next() {
        guard ch == "\\" else { out.append(ch); continue }
        switch it.next() {
        case "n": out.append("\n")
        case "t": out.append("\t")
        case "r": out.append("\r")
        case "\\": out.append("\\")
        case let other?: out.append("\\"); out.append(other)
        case nil: out.append("\\")
        }
    }
    return out
}

func sheetKind(_ k: NumericKind) -> String {
    switch k {
    case .plain: return "plain"
    case .percent: return "percent"
    case .fraction: return "fraction"
    case .multiplier: return "multiplier"
    case .duration: return "duration"
    case .timespan: return "timespan"
    case .timecodeSeconds: return "timecodeSeconds"
    }
}
func sheetFraction(_ f: Rational?) -> String { f.map { " \($0.numerator)/\($0.denominator)" } ?? "" }
func sheetResult(_ r: LineResult) -> String {
    switch r {
    case .blank: return "blank"
    case .skip: return "skip"
    case .title(let t): return "title \(t)"
    case .number(let v, let u, let k, let f):
        return "number \(v) \(u ?? "-") \(sheetKind(k))\(sheetFraction(f))"
    case .variable(let n, let v, let k, let f):
        return "variable \(n): \(v) \(sheetKind(k))\(sheetFraction(f))"
    case .variableInt(let n, let v, let rad): return "varint \(n): \(v) \(rad)"
    case .money(let v, let c): return "money \(v) \(c)"
    case .date(let y, let m, let d, let s): return "date \(y)-\(m)-\(d) \(s)"
    case .boolean(let b): return "bool \(b)"
    case .integer(let v, let rad): return "int \(v) \(rad)"
    case .brokenToken(let line): return "broken \(line)"
    case .error(let m): return "error \(m)"
    default: return "other \(r)"
    }
}
func sheetMeta(_ m: SheetLineMetadata) -> String {
    switch m {
    case .ordinary: return "ordinary"
    case .legacyTotal: return "legacyTotal"
    case .subtotal: return "subtotal"
    case .grandTotal: return "grandTotal"
    case .tagAggregate: return "tagAggregate"
    case .divider: return "divider"
    case .dynamic: return "dynamic"
    }
}
func sheetLine(_ l: SheetLine) -> String {
    "\(sheetResult(l.result)) total=\(l.isTotal ? 1 : 0) meta=\(sheetMeta(l.metadata)) dyn=\(l.isDynamic ? 1 : 0)"
}
func sheetToken(_ t: TokenResolution) -> String {
    let st: String
    switch t.state {
    case .active(let v, let u, let d): st = "active \(v) \(u ?? "-") \(d)"
    case .activeKinded(let v, let u, let k, let f, let d):
        st = "kinded \(v) \(u ?? "-") \(sheetKind(k))\(sheetFraction(f)) \(d)"
    case .activeBool(let b, let d): st = "bool \(b) \(d)"
    case .activeInteger(let v, let r, let d): st = "int \(v) \(r) \(d)"
    case .activeCoordinate(let c, _, _, let d): st = "coord \(c) \(d)"
    case .broken(let line): st = "broken \(line)"
    }
    return "\(t.location) \(st)"
}

func sheetConstants(_ profile: String) -> [UserConstant] {
    guard profile == "constants" else { return [] }
    return [UserConstant(name: "TAX", expression: "20%"),
            UserConstant(name: "total", expression: "7"),
            UserConstant(name: "subtotal", expression: "5"),
            UserConstant(name: "grand total", expression: "3")]
}
func sheetLocalUnits(_ profile: String) -> LocalUnitSystem? {
    switch profile {
    case "metric": return .metric
    case "us": return .us
    case "uk": return .uk
    default: return nil
    }
}
func sheetUUID(_ index: Int, _ salt: Character) -> UUID {
    let tail = String(format: "%012d", abs(index))
    return UUID(uuidString: "\(salt)0000000-0000-4000-8000-\(tail)")!
}
func sheetRefs(_ raw: String, ids: [UUID]) -> [AnswerReference] {
    guard !raw.isEmpty else { return [] }
    return raw.split(separator: ";").compactMap { part in
        let f = part.split(separator: ",").map { Int($0) ?? 0 }
        guard f.count == 3 else { return nil }
        let id = f[0] >= 0 && f[0] < ids.count ? ids[f[0]] : UUID(uuidString: "FFFFFFFF-FFFF-4FFF-8FFF-FFFFFFFFFFFF")!
        return AnswerReference(sourceLineID: id, labelLine: f[1], location: f[2])
    }
}

@MainActor func recordSheets(_ file: String) {
    let text = try! String(contentsOfFile: file, encoding: .utf8)
    var calendar = Calendar(identifier: .gregorian)
    calendar.timeZone = TimeZone(identifier: "UTC")!
    calendar.locale = Locale(identifier: "en_US_POSIX")
    let now = calendar.date(from: DateComponents(year: 2026, month: 3, day: 15, hour: 12))!
    let units = UnitResolver.resolve(customRows, constants: [UserConstant(name: "price", expression: "10")]).context
    for line in text.components(separatedBy: "\n") where !line.isEmpty {
        let f = line.components(separatedBy: "\t")
        guard f.count == 6 else { fatalError("bad sheet case: \(line)") }
        let (name, mode, formatName, profile) = (f[0], f[1], f[2], f[3])
        let content = sheetDec(f[4])
        let rawRefs = f[5]
        let ctx = contexts.first { $0.0 == formatName }!.1
        let constants = sheetConstants(profile)
        let local = sheetLocalUnits(profile)
        let random = RandomEvaluationContext(sheetID: nil, draw: { min($0 + 2, $1) })
        let output: String
        unportedLane = false
        if mode == "resolve" {
            let rawLines = content.components(separatedBy: "\n")
            var ids: [UUID] = []
            // The caller writes explicit line ids in the content? Use index-stable ids.
            for i in rawLines.indices { ids.append(sheetUUID(i, "A")) }
            let refs = sheetRefs(rawRefs, ids: ids)
            let resolved = resolveSheet(content: content, lineIDs: ids, references: refs,
                                        rates: rates, decimalPlaces: 2, now: now, calendar: calendar,
                                        constants: constants, context: ctx, unitContext: units,
                                        random: random, localUnits: local)
            let rows = resolved.lines.map { "L\($0.sourceLineIndex) \(sheetLine($0))" }
            let toks = resolved.tokens.map { "T\(sheetToken($0))" }
            output = (rows + toks).joined(separator: "\n")
        } else {
            var variables: [String: Double] = [:]
            let rows = evaluateSheet(content, variables: &variables, rates: rates, decimalPlaces: 2,
                                     now: now, calendar: calendar, constants: constants,
                                     context: ctx, unitContext: units, random: random,
                                     localUnits: local)
            output = rows.enumerated().map { "L\($0.offset) \(sheetLine($0.element))" }.joined(separator: "\n")
        }
        if unportedLane && CommandLine.arguments.count < 4 { continue }
        print("\(line)\t\(sheetEnc(output))")
    }
}

/// Colored ranges and shown answers of every line.
@MainActor func recordView(_ file: String) {
    let text = try! String(contentsOfFile: file, encoding: .utf8)
    var calendar = Calendar(identifier: .gregorian)
    calendar.timeZone = TimeZone(identifier: "UTC")!
    calendar.locale = Locale(identifier: "en_US_POSIX")
    let now = calendar.date(from: DateComponents(year: 2026, month: 3, day: 15, hour: 12))!
    let units = UnitResolver.resolve(customRows, constants: [UserConstant(name: "price", expression: "10")]).context
    for line in text.components(separatedBy: "\n") where !line.isEmpty {
        let f = line.components(separatedBy: "\t")
        let content = sheetDec(f[4])
        let ctx = contexts.first { $0.0 == f[2] }!.1
        let constants = sheetConstants(f[3])
        let random = RandomEvaluationContext(sheetID: nil, draw: { min($0 + 2, $1) })
        let count = content.components(separatedBy: "\n").count
        let ids = (0..<count).map { sheetUUID($0, "A") }
        let refs = sheetRefs(f[5], ids: ids)
        unportedLane = false
        let resolved = resolveSheet(content: content, lineIDs: ids, references: refs,
                                    rates: rates, decimalPlaces: 2, now: now, calendar: calendar,
                                    constants: constants, context: ctx, unitContext: units,
                                    random: random, localUnits: nil)
        let spans = SyntaxClassifier.spans(for: content, rates: rates, decimalPlaces: 2,
                                           constants: constants, context: ctx, unitContext: units,
                                           now: now, calendar: calendar)
        if unportedLane { continue }
        let total = SheetFooterStatistics.compute(resolved.lines, statistic: .sum)
        let shown = resolved.lines.map { l -> String in
            let s = AnswerDisplay.displayText(for: l.result, decimalPlaces: 4, context: ctx) ?? "-"
            let c = AnswerDisplay.text(for: l.result, decimalPlaces: 4, context: ctx) ?? "-"
            // The copy of a negative amount reads `$-5.00` in 5.0.1.
            return "\(s) | \(c.range(of: "^\\D{1,4}-\\d", options: .regularExpression) == nil ? c : s)"
        }
        let rows = zip(shown, spans).map { s, spans in
            s + " | " + spans.map { "\($0.role) \($0.range.location)+\($0.range.length)" }.joined(separator: ", ")
        }
        print("\(line)\t\(sheetEnc((rows + ["total \(total?.doubleValue.map { "\($0)" } ?? "-")"]).joined(separator: "\n")))")
    }
}
