import Foundation
@testable import NumlexCore

let rates = Rates(base: "USD", rates: ["USD": 1, "EUR": 0.9, "RUB": 90, "GBP": 0.8, "JPY": 150.5, "CUP": 24, "KZT": 470])
let customRows: [UserUnitDefinition] = [
    .init(name: "apple", definition: "new unit"), .init(name: "crate", definition: "12 apple"),
    .init(name: "Sprint", definition: "2 weeks"), .init(name: "epic", definition: "3 sprint"),
    .init(name: "loopa", definition: "2 loopb"), .init(name: "loopb", definition: "2 loopa"),
    .init(name: "meter", definition: "2 m"), .init(name: "dup", definition: "1 m"), .init(name: "DUP", definition: "1 m"),
    .init(name: "bad1", definition: "1 m"), .init(name: "half", definition: "0.5"), .init(name: "thing", definition: "1,000 kg"),
    .init(name: "", definition: ""), .init(name: "only", definition: ""), .init(name: "ghost", definition: "3 nothings"),
    .init(name: "big one", definition: "1.5 km/h"), .init(name: "price", definition: "1 m"), .init(name: "temp", definition: "2 celsius"),
    .init(name: "mixnum", definition: "1,0.5 m"), .init(name: "zero", definition: "0 m"),
]
func describe(_ u: UnitExpr?) -> String {
    guard let u else { return "nil" }
    let kind: String
    switch u.kind {
    case .factor: kind = "factor"
    case .temperature(let t): kind = "\(t)"
    case .currency(let c): kind = c
    case .fuel(let f, let r): kind = "fuel \(f) \(r)"
    }
    let v = u.vector
    return "\(u.label)|\(u.customAxis == nil ? u.name : "axis\(u.customAxis!)")|\(u.family)|\(v.l),\(v.m),\(v.t),\(v.a),\(v.i)|\(u.toBase)|\(kind)"
}
func describe(_ r: Result<Quantity, QuantityError>) -> String {
    switch r {
    case .success(let q): return "\(q.value)|\(describe(q.display))"
    case .failure(let e):
        if case .incompatible = e { return "incompatible" }
        return "\(e)"
    }
}
func describe(_ r: LineResult?) -> String {
    switch r {
    case nil: return "nil"
    case .number(let v, let u, _, _): return "\(v) \(u ?? "-")"
    case .error(let m): return "error \(m)"
    default: return "other"
    }
}
@MainActor func recordUnits(_ corpus: [String]) {
    let custom = UnitResolver.resolve(customRows, constants: [UserConstant(name: "price", expression: "10")])
    for (i, r) in custom.rows.enumerated() { row("custom", "legacy", "\(i)") { "\(r.status) \(describe(r.resolved))" } }
    var words: Set<String> = ["", " ", "dB", "nothing", "cm3", "km2", "m^4", "m^", "km per hour", "km per", "m/s/s", "kg*m/s^2", "(kg*m)/(s^2)",
        "((((m))))", "B/s", "Mb/s", "J/s", "Nm/rad", "N·m", "usd/h", "C/m", "l/100km", "L per (100 km)", "nautical miles/h", "In.", "in .", "ω", "μm",
        "apple", "apples", "Crates", "SPRINT", "sprints", "big one", "apple/day", "epic", "\u{212A}", "\u{212B}", "KG", "Kg", "mB", "mb", "pa", "PA", "kPa", "kpa"]
    for u in UnitCatalog.all {
        for a in u.aliases + [u.label] {
            words.formUnion([a, a.lowercased(), a.uppercased(), a.capitalized, a + "s", a + "2", a + "³", "k" + a, "m" + a, "M" + a, a + "/s", "kg*" + a, a + "^2"])
        }
    }
    let legacy = NumberFormatContext.legacy
    for w in words.sorted() {
        row("unit", "legacy", w) { describe(custom.context.resolveExpression(w)?.unit) }
        row("label", "legacy", w) { describe(custom.context.resolveLabel(w)) }
        row("token", "legacy", w) { describe(UnitCatalog.resolveToken(w).map(UnitCatalog.expr(of:))) }
    }
    let labels = ["", "m", "cm", "km", "ft", "m²", "ha", "L", "m³", "kg", "g", "lb", "s", "h", "min", "ms", "days", "km/h", "m/s", "mph", "kn", "m/s²",
        "N", "J", "kJ", "kWh", "W", "kW", "N·m", "Pa", "bar", "Hz", "Bq", "Gy", "Sv", "rad", "deg", "B", "MB", "Mb", "Mb/s", "MB/s", "A", "V", "Ω", "C",
        "kg/m³", "g/L", "C°", "F°", "K°", "R°", "USD", "EUR", "KZT", "CHF", "L/100km", "km/L", "US mpg", "L/km", "px", "lm", "cd", "apple", "crate", "Sprint", "L/h", "g/km", "1/h", "km/L", "mi/gal"]
    let units = labels.map { $0.isEmpty ? Quantity.unitless.display : custom.context.resolveLabel($0) }
    for (la, a) in zip(labels, units) {
        guard let a else { continue }
        for v in [3.0, -2.5, 0] { for n in [2, 3, 4] {
            row("power", "legacy", "\(v);\(la);\(n)") { describe(Quantity(value: v, display: a).powered(n)) } } }
        for (lb, b) in zip(labels, units) {
            guard let b else { continue }
            for (x, y) in [(7.5, 2.0), (5.0, 1.0), (3.0, 0.0)] {
                let p = Quantity(value: x, display: a), q = Quantity(value: y, display: b)
                let input = "\(x);\(la);\(y);\(lb)"
                row("add", "legacy", input) { describe(p.added(q)) }
                row("sub", "legacy", input) { describe(p.subtracted(q)) }
                row("mul", "legacy", input) { describe(p.multiplied(q)) }
                row("div", "legacy", input) { describe(p.divided(q)) }
            }
            for x in [7.5, 0, -40] {
                row("convert", "legacy", "\(x);\(la);\(lb)") { describe(Quantity(value: x, display: a).converted(to: b, rates: rates)) }
                row("linked", "west", "\(x);\(la);to \(lb)") { describe(linkedConversionResult(line: "\u{FFFC} to \(lb)", markerAt: 0, value: x,
                    carriedUnit: la.isEmpty ? nil : la, rates: rates, decimalPlaces: 2, context: contexts[2].1, unitContext: custom.context)) }
            }
            for s in ["in \(lb)", "\(lb) to m", "\(lb) in km/h"] {
                row("linked", "legacy", "12.5;\(la);\(s)") { describe(linkedConversionResult(line: "\u{FFFC} \(s)", markerAt: 0, value: 12.5,
                    carriedUnit: la.isEmpty ? nil : la, rates: rates, decimalPlaces: 2, unitContext: custom.context)) }
            }
        }
        for rep in ["mg to kg", "in cm", "in to cm", "inch in cm", "meters to km"] {
            row("linked", "legacy", "12.5;\(la);\(rep)") { describe(linkedConversionResult(line: "\u{FFFC} \(rep)", markerAt: 0, value: 12.5,
                carriedUnit: la.isEmpty ? nil : la, rates: rates, decimalPlaces: 2, unitContext: custom.context)) }
        }
    }
    var lines = corpus
    for n in ["3", "1,234.5", "1.234,5", "1 234,5", "-40", "1e3", "1.23", "1,5", "12k", "$5", "€1.234", "CA$.5", "+7", "1,234,567", "1.5.2", "5,", "٣"] {
        for (i, a) in labels.enumerated() {
            let b = labels[(i * 7 + n.count) % labels.count]
            lines += ["\(n) \(a) to \(b)", "\(n) \(a) in \(b)", "\(n)\(a) to \(b)", "\(n) \(a) TO \(b) in m", "  \(n)  \(a)  in  to  \(b) "]
        }
    }
    let codes = ["usd", "Usd", "EUR", "cup", "CUP", "all", "try", "xyz", "rub"]
    for n in ["5", "1,200.50", "5k", "1'000", "(2+3)", "1 000", ".5", "7."] {
        for c in codes { lines += ["\(n) \(c)", "\(n)\(c)", "\(n) \(c) + 3 \(codes[1])", "a \(n) \(c)2", "\(n)  \(c)."] }
        for (m, _) in CurrencyPresentation.markers { lines += ["\(m)\(n)", "\(n)\(m)", "a\(m)\(n)", "\(m)\(m)\(n) + \(n)\(m)x", "\(n) \(m)", "\(m)\(n)k% \(m)"] }
    }
    for line in lines {
        for (name, ctx) in contexts where name != "na" {
            row("line", name, line) { describe(tryConversion(line, rates: rates, decimalPlaces: 2, context: ctx, unitContext: custom.context)) }
        }
        // Lower-casing İ shifts every range after it.
        if !line.contains("İ") { row("shape", "legacy", line) {
            guard let s = conversionShape(line) else { return "nil" }
            func r(_ n: NSRange?) -> String { n.map { "\($0.location)+\($0.length)" } ?? "-" }
            return [r(s.symbolRange), r(s.numberRange), r(s.fromRange), r(s.toRange)].joined(separator: " ")
        } }
        row("mentions", "legacy", line) {
            CurrencyAnnotations.occurrences(in: line).map { o in
                "\(o.code) \(o.range.location)+\(o.range.length) \(o.shape == .symbolMarker) \(o.isPrefix) \(o.amountEnd) \(CurrencyAnnotations.amountStart(in: line, amountEnd: o.amountEnd))"
            }.joined(separator: ", ")
        }
    }
    for v in values { for c in ["USD", "jpy", "KWD", "CHF", "CLF"] { row("money", "legacy", "\(v);\(c)") { formatMoney(v, code: c) } } }
    for v in [0.125, 0.375, 2.675, 1.005, 0.5, 1.5, 2.5, 99.995, 999999.995] { for c in ["USD", "jpy", "KWD"] { row("money", "legacy", "\(v);\(c)") { formatMoney(v, code: c) } } }
    _ = legacy
}
