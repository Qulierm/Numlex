import Foundation
@testable import NumlexCore

private func geoResultText(_ result: LineResult) -> String {
    switch result {
    case .blank: return "blank"
    case .skip: return "skip"
    case .title(let t): return "title \(t)"
    case .number(let v, let u, let k, let f):
        return "number \(v) \(u ?? "-") \(k)\(f.map { " \($0.numerator)/\($0.denominator)" } ?? "")"
    case .variable(let n, let v, let k, _): return "variable \(n): \(v) \(k)"
    case .money(let v, let c): return "money \(v) \(c)"
    case .date(let y, let m, let d, let s): return "date \(y)-\(m)-\(d) \(s)"
    case .boolean(let b): return "bool \(b)"
    case .error(let m): return "error \(m)"
    case .location(let name, let country, let c):
        return "location \(name) \(country ?? "-") \(c.latitude) \(c.longitude)"
    case .dms(let p):
        return "dms \(p.degrees) \(p.minutes) \(p.seconds) \(p.negative)"
    case .integer(let v, let r): return "int \(v) \(r)"
    default: return "other \(result)"
    }
}

private func geoText(_ result: LineResult, _ ctx: NumberFormatContext) -> String {
    return AnswerDisplay.text(for: result, decimalPlaces: 6, context: ctx) ?? "nil"
}

func recordGeo(_ lines: [String]) {
    let weather = WeatherContext(snapshots: ["london": WeatherSnapshot(
        queryKey: "london", displayQuery: "London", placeName: "London",
        country: "United Kingdom", latitude: 51.5074, longitude: -0.1278,
        temperatureCelsius: 18.5, fetchedAt: Date(timeIntervalSince1970: 1_700_000_000),
        apparentCelsius: 17.25, highCelsius: 25.1, lowCelsius: 12.4)])
    let geo = GeoContext(snapshots: [
        "london": GeoSnapshot(placeKey: "london", displayPlace: "London", placeName: "London",
                              country: "United Kingdom", latitude: 51.5074, longitude: -0.1278,
                              fetchedAt: Date(timeIntervalSince1970: 1_700_000_000)),
        "paris": GeoSnapshot(placeKey: "paris", displayPlace: "Paris", placeName: "Paris",
                             country: "France", latitude: 48.8566, longitude: 2.3522,
                             fetchedAt: Date(timeIntervalSince1970: 1_700_000_000)),
    ])
    let west = NumberFormatContext.resolve(RegionalNumberPreferences(
        region: .westernEurope, convertForeignOnPaste: false,
        showThousandsSeparator: true, useCompactNotation: false))
    let contexts: [(String, NumberFormatContext, WeatherContext, GeoContext)] = [
        ("ready", .legacy, weather, geo),
        ("empty", .legacy, .empty, .empty),
        ("west", west, weather, geo),
    ]
    for line in lines {
        for (name, context, w, g) in contexts {
            let resolved = resolveSheet(content: line, lineIDs: [UUID()], references: [],
                                        rates: Rates(), decimalPlaces: 6,
                                        weather: w, geo: g, context: context)
            let result = resolved.lines[0].result
            print("\(name)\t\(line)\t\(geoResultText(result))\t\(geoText(result, context))")
        }
    }
}

private func roleName(_ r: SyntaxRole) -> String {
    switch r {
    case .number: return "number"
    case .operatorGlyph: return "operatorGlyph"
    case .variable: return "variable"
    case .conversion: return "conversion"
    case .specifier: return "specifier"
    case .moneyMarker: return "moneyMarker"
    case .hashMarker: return "hashMarker"
    case .hashBody: return "hashBody"
    case .label: return "label"
    case .tagMarker: return "tagMarker"
    case .tagBody: return "tagBody"
    case .divider: return "divider"
    }
}

private func spanText(_ spans: [SyntaxSpan]) -> String {
    spans.map { "\(roleName($0.role)) \($0.range.location)+\($0.range.length)" }.joined(separator: ", ")
}

func recordGeoSpans(_ lines: [String]) {
    let weather = WeatherContext(snapshots: ["london": WeatherSnapshot(
        queryKey: "london", displayQuery: "London", placeName: "London",
        country: "United Kingdom", latitude: 51.5074, longitude: -0.1278,
        temperatureCelsius: 18.5, fetchedAt: Date(timeIntervalSince1970: 1_700_000_000),
        apparentCelsius: 17.25, highCelsius: 25.1, lowCelsius: 12.4)])
    let geo = GeoContext(snapshots: [
        "london": GeoSnapshot(placeKey: "london", displayPlace: "London", placeName: "London",
                              country: "United Kingdom", latitude: 51.5074, longitude: -0.1278,
                              fetchedAt: Date(timeIntervalSince1970: 1_700_000_000)),
        "paris": GeoSnapshot(placeKey: "paris", displayPlace: "Paris", placeName: "Paris",
                             country: "France", latitude: 48.8566, longitude: 2.3522,
                             fetchedAt: Date(timeIntervalSince1970: 1_700_000_000)),
    ])
    let west = NumberFormatContext.resolve(RegionalNumberPreferences(
        region: .westernEurope, convertForeignOnPaste: false,
        showThousandsSeparator: true, useCompactNotation: false))
    let contexts: [(String, NumberFormatContext, WeatherContext, GeoContext)] = [
        ("ready", .legacy, weather, geo),
        ("empty", .legacy, .empty, .empty),
        ("west", west, weather, geo),
    ]
    for line in lines {
        for (name, context, w, g) in contexts {
            let spans = SyntaxClassifier.spans(for: line, rates: Rates(), decimalPlaces: 6,
                                               context: context, weather: w, geo: g)
            print("\(name)\t\(line)\t\(spanText(spans[0]))")
        }
    }
}
