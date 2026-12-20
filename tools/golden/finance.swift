import Foundation
@testable import NumlexCore

struct FinanceGoldenContext {
    let format: NumberFormatContext
    let rates: Rates
    let financial: FinancialContext
}

private let financeContextDE = NumberFormatContext(
    locale: Locale(identifier: "de_DE"),
    decimalSeparator: ",",
    groupingSeparator: ".",
    argumentSeparator: ";",
    displayGrouping: true,
    compactNotation: false,
    convertForeignOnPaste: false
)

private func financeGoldenContext(_ key: String) -> FinanceGoldenContext? {
    let income = IncomeTaxCatalog.shared
    let cpi = CPICatalog.shared
    switch key {
    case "defaults":
        return FinanceGoldenContext(format: .legacy, rates: Rates(), financial: .defaults)
    case "app":
        return FinanceGoldenContext(format: .legacy, rates: Rates(),
                                    financial: FinancialContext.app(tax: .defaults))
    case "appTax":
        return FinanceGoldenContext(
            format: .legacy, rates: Rates(),
            financial: FinancialContext.app(
                tax: TaxPreferences(preset: "GB", name: "VAT", ratePercent: 15)))
    case "tax15":
        return FinanceGoldenContext(
            format: .legacy, rates: Rates(),
            financial: FinancialContext(
                tax: TaxPreferences(preset: "GB", name: "VAT", ratePercent: 15)))
    case "tax8":
        return FinanceGoldenContext(
            format: .legacy, rates: Rates(),
            financial: FinancialContext(
                tax: TaxPreferences(preset: "", name: "Sales Tax", ratePercent: 8)))
    case "taxCustom":
        return FinanceGoldenContext(
            format: .legacy, rates: Rates(),
            financial: FinancialContext(
                tax: TaxPreferences(preset: "", name: "My Tax", ratePercent: 15)))
    case "taxUS0":
        return FinanceGoldenContext(
            format: .legacy, rates: Rates(),
            financial: FinancialContext(
                tax: TaxPreferences(preset: "US", name: "Sales Tax", ratePercent: 0)))
    case "tax150":
        return FinanceGoldenContext(
            format: .legacy, rates: Rates(),
            financial: FinancialContext(
                tax: TaxPreferences(preset: "", name: "VAT", ratePercent: 150)))
    case "west":
        return FinanceGoldenContext(format: financeContextDE, rates: Rates(),
                                    financial: .defaults)
    case "westTax":
        return FinanceGoldenContext(
            format: financeContextDE, rates: Rates(),
            financial: FinancialContext(
                tax: TaxPreferences(preset: "GB", name: "VAT", ratePercent: 15)))
    case "incomeRates":
        return FinanceGoldenContext(
            format: .legacy, rates: Rates(base: "USD", rates: ["USD": 1, "EUR": 0.9]),
            financial: FinancialContext(tax: .defaults, incomeTaxTables: income, cpi: nil))
    case "incomeEmptyRates":
        return FinanceGoldenContext(
            format: .legacy, rates: Rates(base: "USD", rates: ["USD": 1]),
            financial: FinancialContext(tax: .defaults, incomeTaxTables: income, cpi: nil))
    case "cpi":
        return FinanceGoldenContext(
            format: .legacy, rates: Rates(),
            financial: FinancialContext(tax: .defaults, incomeTaxTables: nil, cpi: cpi))
    case "catalogs":
        return FinanceGoldenContext(
            format: .legacy, rates: Rates(),
            financial: FinancialContext(tax: .defaults, incomeTaxTables: income, cpi: cpi))
    default:
        return nil
    }
}

private func financeEsc(_ text: String) -> String {
    text.replacingOccurrences(of: "\t", with: "\\t")
        .replacingOccurrences(of: "\n", with: "\\n")
}

private func financeUnesc(_ text: String) -> String {
    text.replacingOccurrences(of: "\\n", with: "\n")
        .replacingOccurrences(of: "\\t", with: "\t")
}

private func financeKind(_ kind: NumericKind) -> String {
    switch kind {
    case .plain: return "plain"
    case .percent: return "percent"
    case .fraction: return "fraction"
    case .multiplier: return "multiplier"
    case .duration: return "duration"
    case .timespan: return "timespan"
    case .timecodeSeconds: return "timecodeSeconds"
    }
}

private func financeFraction(_ value: Rational?) -> String {
    value.map { " \($0.numerator)/\($0.denominator)" } ?? ""
}

private func financeResultText(_ result: LineResult?) -> String {
    switch result {
    case nil: return "nil"
    case .number(let value, let unit, let kind, let fraction):
        return "number \(value) \(unit ?? "-") \(financeKind(kind))\(financeFraction(fraction))"
    case .variable(let name, let value, let kind, let fraction):
        return "variable \(name): \(value) \(financeKind(kind))\(financeFraction(fraction))"
    case .integer(let value, let radix): return "int \(value) \(radix)"
    case .variableInt(let name, let value, let radix):
        return "varint \(name): \(value) \(radix)"
    case .money(let value, let code): return "money \(value) \(code)"
    case .date(let year, let month, let day, let showsYear):
        return "date \(year)-\(month)-\(day) \(showsYear)"
    case .boolean(let value): return "\(value)"
    case .error(let message): return "error \(message)"
    default: return "other \(result!)"
    }
}

@MainActor func recordFinance(_ rows: [String]) {
    var calendar = Calendar(identifier: .gregorian)
    calendar.timeZone = TimeZone(identifier: "UTC")!
    let now = calendar.date(from: DateComponents(year: 2026, month: 3, day: 15, hour: 12))!
    for raw in rows {
        let parts = raw.split(separator: "\t", maxSplits: 1, omittingEmptySubsequences: false)
        guard parts.count == 2 else {
            print("bad finance row \(raw)")
            continue
        }
        let key = String(parts[0])
        let line = financeUnesc(String(parts[1]))
        guard let context = financeGoldenContext(key) else {
            print("unknown finance context \(key)")
            continue
        }
        var variables: [String: Double] = [:]
        let result = evalLine(line, variables: &variables, rates: context.rates,
                              decimalPlaces: 10, now: now, calendar: calendar,
                              context: context.format, unitContext: .builtIns,
                              financial: context.financial)
        let resultText = financeResultText(result)
        let shown = result.flatMap {
            AnswerDisplay.displayText(for: $0, decimalPlaces: 10, context: context.format)
        } ?? "-"
        let copied = result.flatMap {
            AnswerDisplay.text(for: $0, decimalPlaces: 10, context: context.format)
        } ?? "-"
        print("\(key)\t\(financeEsc(line))\t\(financeEsc(resultText))\t\(financeEsc(shown))\t\(financeEsc(copied))")
    }
}
