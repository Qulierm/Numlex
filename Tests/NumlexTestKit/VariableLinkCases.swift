import Foundation
import NumlexCore

/// Hovering a variable points at its first declaration.
public let variableLinkCases: [EngineCase] = [
    EngineCase("variable-links-point-to-first-declaration") {
        try expectEqual(links("цена = 100\nцена × 2\nцена = 200\nитог = цена + 5\nитог"),
                        ["цена@11>0", "цена@20>0", "цена@38>0", "итог@47>31"])
        // Indented and multiword names; the longest name wins.
        try expectEqual(links("rent = 1\n  monthly rent = 5\nMonthly  Rent × rent"),
                        ["rent@19>0", "Monthly  Rent@28>11", "rent@44>0"])
        // Names that carry units, money and integers.
        try expectEqual(links("len = 5 km\nlen in m\nbits = 0xFF\nbits + 1\ncash = $5\ncash × 2"),
                        ["len@11>0", "bits@32>20", "cash@51>41"])
    },
    EngineCase("variable-links-skip-what-is-not-a-use") {
        try expectEqual(links("price = 100"), [])
        try expectEqual(links("price × 2\nprice = 100"), [])
        try expectEqual(links("price = 100\n// price × 2\n# price\nnote about price\nprices × 2"), [])
        // The engine tells `P` from `p`, so the link does too.
        try expectEqual(links("p = 100\nP + 1"), [])
        try expectEqual(links("p == 1\np + 1"), [])
    },
]

/// `name@usage>definition`, checked to be the same name on both ends.
private func links(_ text: String) -> [String] {
    let spans = SyntaxClassifier.spans(for: text, rates: Rates(), decimalPlaces: 2)
    let ns = text as NSString
    return VariableLinks.links(in: text, spans: spans).map {
        let name = ns.substring(with: $0.usage)
        let same = canonicalNameKey(ns.substring(with: $0.definition)) == canonicalNameKey(name)
        return "\(name)@\($0.usage.location)>\(same ? "\($0.definition.location)" : "?")"
    }
}
