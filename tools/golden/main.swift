import Foundation
import NumlexCore

let corpus = try String(contentsOfFile: CommandLine.arguments[1], encoding: .utf8)
    .components(separatedBy: "\n").filter { !$0.isEmpty }
func prefs(_ r: NumberRegionPreset, _ compact: Bool) -> NumberFormatContext {
    .resolve(RegionalNumberPreferences(region: r, convertForeignOnPaste: false,
                                       showThousandsSeparator: true, useCompactNotation: compact))
}
let contexts: [(String, NumberFormatContext)] = [
    ("legacy", .legacy), ("na", prefs(.northAmerica, true)),
    ("west", prefs(.westernEurope, false)), ("east", prefs(.easternEurope, true)),
]
let vars: [String: TypedScalar] = [
    "price": .number(10), "a": .number(3), "rate": .number(value: 0.1, kind: .percent), "flag": .bool(true),
]
func esc(_ s: String) -> String { s.replacingOccurrences(of: "\t", with: "\\t") }
func row(_ api: String, _ ctx: String, _ input: String, _ body: () throws -> String) {
    let out: String
    do { out = try body() } catch {
        out = "error " + ((error as? LocalizedError)?.errorDescription ?? "\(error)")
    }
    print("\(api)\t\(ctx)\t\(esc(input))\t\(esc(out))")
}
let mode = CommandLine.arguments.count > 2 ? CommandLine.arguments[2] : "expressions"
if mode == "expressions" { for line in corpus {
    for (name, ctx) in contexts where name == "legacy" || name == "west" || name == "east" {
        row("normalize", name, line) { normalizeExprCorrect(line, context: ctx) }
        row("numeric", name, line) {
            let r = try evaluateExpressionKinded(line, variables: vars, context: ctx)
            return "\(r.value) \(r.kind)"
        }
        row("typed", name, line) {
            switch try evaluateTypedExpression(line, variables: vars, context: ctx) {
            case .number(let v, let k): return "\(v) \(k)"
            case .bool(let b): return "\(b)"
            }
        }
    }
    row("operand", "legacy", line) {
        let r = try evaluateOperand(line, variables: vars, context: .legacy)
        return "\(r.value) \(r.kind) \(r.shape)"
    }
}
}
var values: [Double] = [0, -0.0, 1, -1, 999, 1000, 1234.5, 999999, 1e6, 2.5e9, 1.5e15, 1e15, 1e16, 5e22, -2.5e200,
                        0.1 + 0.2, 1.0 / 3, 10.0 / 3, 9460730472580.8, 1e-5, 1.5e-7, 2.5e-200, 0.005, 1.005, -0.04,
                        123456789.987654321, 9.9999999e15, 1e100, 1e308, 5e-324, 0.0001, 0.00012345]
nonisolated(unsafe) var seed: UInt64 = 42
func next() -> UInt64 { seed &+= 0x9E3779B97F4A7C15; var z = seed; z = (z ^ (z >> 30)) &* 0xBF58476D1CE4E5B9
    z = (z ^ (z >> 27)) &* 0x94D049BB133111EB; return z ^ (z >> 31) }
for _ in 0..<400 {
    let unit = Double(next() >> 11) / Double(1 << 53)
    values.append((unit - 0.5) * pow(10, Double(Int(next() % 40)) - 15))
}
if mode == "geo" { recordGeo(corpus) } else if mode == "geospans" { recordGeoSpans(corpus) } else if mode == "typing" { recordTyping(corpus) } else if mode == "notations" { recordNotations(values) } else if mode == "units" { recordUnits(corpus) } else if mode == "lines" { recordLines(corpus) } else if mode == "sheets" { recordSheets(CommandLine.arguments[1]) } else if mode == "view" { recordView(CommandLine.arguments[1]) } else if mode == "finance" { recordFinance(corpus) } else {
for v in values {
    for (name, ctx) in contexts { for p in [0, 2, 7, 10] {
        row("display\(p)", name, "\(v)") { formatDisplayValue(v, decimalPlaces: p, context: ctx) }
    } }
}
}
