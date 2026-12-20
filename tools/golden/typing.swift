import Foundation
@testable import NumlexCore

@MainActor func recordTyping(_ corpus: [String]) {
    let all = InputPreferences(padOperators: true, replaceAsterisk: true, replaceBacktick: true,
                               quickOperators: true, groupNumbers: true, insertPreviousAnswer: true)
    for line in corpus { for (name, ctx) in contexts where name != "na" {
        row("typing", name, line) {
            InputFormatting.formatLine(line, prefs: all, context: ctx)?.text ?? "-"
        }
    } }
}

@MainActor func recordNotations(_ values: [Double]) {
    let patterns = ["0", "#,##0", "#,##0.00", "0.00", "0.##", "#.##", "000.0", "#,##,##0.0#", "0%", "0.0%", "#,##0.0‰",
                    "0.00;'('0.00')'", "0.00;;'zero'0", "'a '0.0' b'", "0000,000", "#,#", "#,####", "0.", "0,0.00", "##0", "0#",
                    "#,##,###,##0", "0.0.0", "0 0", "'x'", "¤0", "0;0;0;0", "#,##0.000000000000"]
    for v in values where abs(v) < 1e16 { for (name, ctx) in contexts { for p in [0, 2, 7] {
        func component(_ n: NumberNotation, _ prefs: NumberPresentationPreferences) -> String {
            NumberPresentation.format(v, category: .plain, notation: n, precision: p, prefs: prefs, context: ctx)
        }
        for n in [NumberNotation.decimal, .scientific, .engineering] {
            row("\(n.rawValue)\(p)", name, "\(v)") { component(n, .defaults) }
        }
        if p == 2 { for f in FractionPreset.allCases {
            row("fraction\(f.rawValue)", name, "\(v)") { component(.fraction, NumberPresentationPreferences(fractionPreset: f)) }
        }
        for pattern in patterns {
            row("pattern \(pattern)", name, "\(v)") {
                NumberPattern.tryValidated(pattern) == nil ? "invalid"
                    : component(.custom, NumberPresentationPreferences(customPattern: pattern))
            }
        } }
    } } }
}
