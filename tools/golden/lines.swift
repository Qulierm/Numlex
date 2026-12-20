import Foundation
@testable import NumlexCore

/// Whole lines, in an empty sheet and after lines that define every kind of
/// value. Skips lines answered by lanes the port does not have yet: those set
/// `unportedLane` in a patched `evalLineTyped`.
@MainActor func recordLines(_ lines: [String]) {
    let units = UnitResolver.resolve(customRows, constants: [UserConstant(name: "price", expression: "10")]).context
    var calendar = Calendar(identifier: .gregorian)
    calendar.timeZone = TimeZone(identifier: "UTC")!
    calendar.locale = Locale(identifier: "en_US_POSIX")
    let now = calendar.date(from: DateComponents(year: 2026, month: 3, day: 15, hour: 12))!
    let sheets: [(String, TypedEnv, LocalUnitSystem?)] = [
        ("empty", TypedEnv(), nil), ("names", namesOfEveryKind(units), nil),
        ("metric", TypedEnv(), .metric), ("us", TypedEnv(), .us), ("uk", TypedEnv(), .uk),
    ]
    for line in lines where LineBudget.accepts(line) {
        for (sheet, before, localUnits) in sheets {
            for (name, context) in contexts where name != "na" && (localUnits == nil || name == "legacy") {
                var env = before
                unportedLane = false
                let random = RandomEvaluationContext(sheetID: nil, draw: { min($0 + 2, $1) })
                let answer = evalLineTyped(line, env: &env, rates: rates, decimalPlaces: 2, now: now, calendar: calendar,
                                           context: context, unitContext: units, random: random, localUnits: localUnits)
                if unportedLane { continue }
                row(sheet, name, line) {
                    let changes = env.entries.enumerated().filter { i, entry in
                        i >= before.entries.count || before.entries[i].qty != entry.qty || before.entries[i].display != entry.display
                    }
                    return ([lineText(answer)] + changes.map { "\($1.display) = \(valueText($1.qty))" }).joined(separator: " ; ")
                }
            }
        }
    }
}

/// Must match `Fixture::names` in tests/golden/lines.rs.
func namesOfEveryKind(_ units: UnitContext) -> TypedEnv {
    var env = TypedEnv()
    func quantity(_ value: Double, _ unit: String, _ presentation: QuantityPresentation = .standard) -> TypedQty {
        .quantity(Quantity(value: value, display: units.resolveLabel(unit)!, presentation: presentation))
    }
    env.setConstant(display: "TAX", qty: .scalar(value: 0.2, kind: .percent, fraction: nil))
    env.set(display: "price", qty: .scalar(10))
    env.set(display: "a", qty: .scalar(3))
    env.set(display: "rate", qty: .scalar(value: 0.1, kind: .percent, fraction: nil))
    env.set(display: "ratio", qty: .scalar(value: 1.5, kind: .multiplier, fraction: nil))
    env.set(display: "third part", qty: .scalar(value: 1.0 / 3, kind: .fraction, fraction: Rational(numerator: 1, denominator: 3)))
    env.set(display: "zero", qty: .scalar(0))
    env.set(display: "flag", qty: .bool(true))
    env.set(display: "is open", qty: .bool(false))
    env.set(display: "rent", qty: .money(1200, code: "USD"))
    env.set(display: "euros", qty: .money(50, code: "EUR"))
    env.set(display: "net pay", qty: .money(3000, code: "USD"))
    env.set(display: "unit price", qty: .scalar(2.5))
    env.set(display: "dist", qty: quantity(5, "km"))
    env.set(display: "my speed", qty: quantity(60, "km/h"))
    env.set(display: "time", qty: quantity(1.5, "h", .duration))
    env.set(display: "mask", qty: .integer(value: 255, radix: 16))
    env.set(display: "off", qty: .scalar(7))
    env.set(display: "цена", qty: .scalar(99))
    return env
}

func fractionText(_ f: Rational?) -> String { f.map { " \($0.numerator)/\($0.denominator)" } ?? "" }

func lineText(_ answer: LineResult?) -> String {
    switch answer {
    case nil: return "nil"
    case .number(let v, let u, let k, let f): return "\(v) \(u ?? "-") \(k)\(fractionText(f))"
    case .variable(let n, let v, let k, let f): return "\(n): \(v) \(k)\(fractionText(f))"
    case .integer(let v, let r): return "int \(v) \(r)"
    case .variableInt(let n, let v, let r): return "\(n): int \(v) \(r)"
    case .money(let v, let c): return "money \(v) \(c)"
    case .date(let y, let m, let d, let s): return "date \(y)-\(m)-\(d) \(s)"
    case .boolean(let b): return "\(b)"
    case .error(let m): return "error \(m)"
    default: return "other \(answer!)"
    }
}

func valueText(_ value: TypedQty) -> String {
    switch value {
    case .scalar(let v, let k, let f): return "\(v) \(k)\(fractionText(f))"
    case .money(let v, let c): return "money \(v) \(c)"
    case .bool(let b): return "\(b)"
    case .quantity(let q): return "\(q.value) \(q.display.label) \(q.presentation)"
    case .integer(let v, let r): return "int \(v) \(r)"
    }
}
