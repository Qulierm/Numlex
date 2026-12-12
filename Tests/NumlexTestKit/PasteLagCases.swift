import Foundation
import NumlexCore

/// The work one edit or redraw costs on a long sheet. A paste used to
/// freeze the app: the live sheet was evaluated twice per redraw, and the
/// line probes compiled their patterns again for every line.
public let pasteLagCases: [EngineCase] = [
    EngineCase("sheet-resolution-runs-once-per-change") {
        let cache = SheetResolutionCache()
        var passes = 0
        let calendar = Calendar(identifier: .gregorian)
        let noon = Date(timeIntervalSinceReferenceDate: 800_000_040)
        func input(_ content: String, epoch: Int = 0, places: Int = 2) -> SheetResolutionInput {
            SheetResolutionInput(
                sheetID: pasteLagIDs[0], content: content,
                lineIDs: Array(pasteLagIDs.prefix(content.components(separatedBy: "\n").count)),
                references: [], rates: Rates(), decimalPlaces: places, constants: [],
                weather: .empty, geo: .empty, context: .legacy, customUnits: [],
                preferences: .defaults, financial: .defaults, randomEpoch: epoch, localUnits: nil)
        }
        func run(_ i: SheetResolutionInput, at now: Date) -> [SheetLine] {
            cache.resolve(i, now: now, calendar: calendar) { i, now, calendar in
                passes += 1
                return resolveSheet(content: i.content, lineIDs: i.lineIDs, references: i.references,
                                    rates: i.rates, decimalPlaces: i.decimalPlaces,
                                    now: now, calendar: calendar)
            }.lines
        }
        let first = run(input("a = 2\na * 3"), at: noon)
        try expectEqual(run(input("a = 2\na * 3"), at: noon.addingTimeInterval(1)), first)
        try expectEqual(passes, 1, "a redraw of an unchanged sheet evaluates nothing")
        let edited = run(input("a = 2\na * 4"), at: noon)
        try expectEqual(passes, 2, "an edit evaluates once")
        try expect(edited != first, "and shows the new answer")
        _ = run(input("a = 2\na * 4", epoch: 1), at: noon)
        try expectEqual(passes, 3, "Recalculate draws new random samples")
        _ = run(input("a = 2\na * 4", epoch: 1, places: 4), at: noon)
        try expectEqual(passes, 4, "a settings change evaluates")
        _ = run(input("a = 2\na * 4", epoch: 1, places: 4), at: noon.addingTimeInterval(60))
        try expectEqual(passes, 5, "clock lines move on with the minute")
    },
    EngineCase("city-lookup-reads-an-index-not-the-catalog") {
        guard let catalog = TimezoneCatalog.shared else {
            throw CaseFailure(message: "timezone catalog missing")
        }
        // The indexed answer is the one the documented full walk gives.
        func walked(_ name: String) -> TimezoneCatalog.CityLookup {
            let key = TimezoneCatalog.normalizedName(name)
            return TimezoneCatalog.resolve(candidates: catalog.cities.filter {
                TimezoneCatalog.normalizedName($0.name) == key
                    || TimezoneCatalog.normalizedName($0.asciiName) == key
            })
        }
        for name in ["Tokyo", "são paulo", "Sao Paulo", "New York City", "San Jose", "Birmingham", "metres"] {
            try expectEqual(catalog.zone(forCity: name), walked(name), name)
        }
        try expectEqual(catalog.canonicalZone("europe/lisbon"), "Europe/Lisbon")
        try expect(catalog.canonicalZone("metres") == nil)
        // 2,000 misses walked the catalog for over ten seconds before.
        let start = ProcessInfo.processInfo.systemUptime
        for _ in 0..<2_000 { _ = catalog.zone(forCity: "m") }
        try expect(ProcessInfo.processInfo.systemUptime - start < 2, "a miss stays cheap")
    },
    EngineCase("declared-names-keep-order-and-compound-count") {
        var env = TypedEnv()
        try expect(!env.hasCompoundNames)
        env.set(display: "rent", qty: .scalar(1))
        env.set(display: "monthly rent", qty: .scalar(2))
        env.set(display: "tax", qty: .scalar(3))
        env.set(display: "Monthly  Rent", qty: .scalar(4))
        try expectEqual(env.names, ["rent", "Monthly  Rent", "tax"], "a reassignment keeps its place")
        try expect(env.hasCompoundNames)
        try expectEqual(env.compoundNames.count, 1)
        try expectEqual(NamedValues.matches(in: "monthly rent + rent", env: env).map(\.display),
                        ["Monthly  Rent", "rent"], "the longest name still wins")
    },
    EngineCase("currency-markers-keep-their-boundaries") {
        func found(_ line: String) -> [String] {
            CurrencyPresentation.markerOccurrences(in: line).map { (line as NSString).substring(with: $0) }
        }
        try expectEqual(found("$45 + 10€ in CN¥5"), ["$", "€", "CN¥"])
        try expectEqual(found("Rp25000 + 100zł"), ["Rp", "zł"])
        try expectEqual(found("2.5K$"), ["$"])
        try expectEqual(found("100Rpm km$5 $$"), [])
        try expectEqual(found("Ruby and Kotlin, 12 lines"), [])
    },
]

private let pasteLagIDs = (0..<8).map { _ in UUID() }
