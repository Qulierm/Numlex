import Foundation
import NumlexCore

// Robustness regressions: tolerant import, background refreshes, quiet
// statuses in the app language, and answers without binary noise.

private final class RobustBox<T>: @unchecked Sendable {
    private let lock = NSLock()
    private var stored: T?
    var value: T? { lock.lock(); defer { lock.unlock() }; return stored }
    func set(_ v: T) { lock.lock(); stored = v; lock.unlock() }
}

private func robustAwait<T: Sendable>(_ op: @escaping @Sendable () async -> T) throws -> T {
    let box = RobustBox<T>()
    let done = DispatchSemaphore(value: 0)
    Task { box.set(await op()); done.signal() }
    guard done.wait(timeout: .now() + 30) == .success, let v = box.value else {
        throw CaseFailure(message: "operation timed out")
    }
    return v
}

/// How many provider requests run at once, and the most there ever were.
private final class RobustGauge: @unchecked Sendable {
    private let lock = NSLock()
    private var running = 0
    private(set) var peak = 0
    private(set) var total = 0
    func enter() { lock.lock(); running += 1; total += 1; peak = max(peak, running); lock.unlock() }
    func leave() { lock.lock(); running -= 1; lock.unlock() }
    func reset() { lock.lock(); peak = running; lock.unlock() }
}

private let robustGeocode = Data("""
{"results": [{"name": "Town", "country": "X", "latitude": 10, "longitude": 20}]}
""".utf8)
private let robustForecast = Data("""
{"current": {"temperature_2m": 18.5, "apparent_temperature": 18},
 "daily": {"temperature_2m_max": [25], "temperature_2m_min": [12]}}
""".utf8)

private func robustTransport(_ gauge: RobustGauge, delayMs: Int) -> WeatherTransport {
    { request in
        gauge.enter()
        defer { gauge.leave() }
        try? await Task.sleep(for: .milliseconds(delayMs))
        let url = request.url!
        return (url.host == WeatherEndpoints.geocodeHost ? robustGeocode : robustForecast,
                HTTPURLResponse(url: url, statusCode: 200, httpVersion: nil, headerFields: nil)!)
    }
}

private func robustDir() throws -> URL {
    let url = URL(fileURLWithPath: NSTemporaryDirectory() + "numlex-robust-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return url
}

/// Starts four fetches, queues six more behind them, cancels the queue,
/// then starts twelve: the limit must still hold for the twelve.
private func robustSlots(_ gauge: RobustGauge, limit: Int,
                         refresh: @escaping @Sendable (Int) async -> Void) throws {
    try robustAwait {
        let running = (0..<limit).map { i in Task { await refresh(i) } }
        try? await Task.sleep(for: .milliseconds(60))
        let queued = (100..<106).map { i in Task { await refresh(i) } }
        try? await Task.sleep(for: .milliseconds(60))
        for t in queued { t.cancel() }
        for t in queued { await t.value }
        for t in running { await t.value }
        gauge.reset()
        await withTaskGroup(of: Void.self) { group in
            for i in 200..<212 { group.addTask { await refresh(i) } }
        }
    }
    try expect(gauge.peak <= limit, "at most \(limit) requests at once, saw \(gauge.peak)")
    try expect(gauge.peak == limit, "cancelled waiters lose no slot, saw \(gauge.peak)")
}

private func robustAnswer(_ content: String, decimalPlaces: Int = 10) -> String? {
    let ids = content.components(separatedBy: "\n").map { _ in UUID() }
    let row = resolveSheet(content: content, lineIDs: ids, references: [],
                           rates: Rates(base: "USD", rates: ["USD": 1, "EUR": 0.5]),
                           decimalPlaces: decimalPlaces).lines.last
    return row.flatMap { AnswerDisplay.text(for: $0.result, decimalPlaces: decimalPlaces) }
}

public let robustnessCases: [EngineCase] = [
    EngineCase("robust-import-unreadable-metadata-costs-only-itself") {
        let a = UUID(), b = UUID()
        let json = """
        {"title": "T", "content": "1\\n2", "isTitleCustom": "yes",
         "lineIDs": ["\(a)", "\(b)"],
         "highlights": [{"lineID": "\(a)", "color": "ultraviolet"},
                        {"lineID": "not a uuid", "color": "blue"},
                        {"lineID": "\(b)", "color": "green"}],
         "references": [{"bad": 1}], "answerDisplay": "nope"}
        """
        let sheet = try JSONDecoder().decode(SheetExport.self, from: Data(json.utf8))
        try expectEqual(sheet.content, "1\n2", "text survives")
        try expectEqual(sheet.lineIDs ?? [], [a, b], "line IDs survive")
        try expectEqual(sheet.highlights ?? [], [LineHighlightPreference(lineID: b, color: .green)],
                        "only the readable highlight stays")
        try expectEqual(sheet.references?.count, 0, "unreadable link dropped")
        try expect(sheet.answerDisplay == nil, "wrong-typed field dropped")
    },
    EngineCase("robust-import-partial-line-ids-are-not-used") {
        let json = #"{"title": "T", "content": "1\n2", "lineIDs": ["\#(UUID())", "x"]}"#
        let sheet = try JSONDecoder().decode(SheetExport.self, from: Data(json.utf8))
        try expect(sheet.lineIDs == nil, "a partial table would name the wrong lines")
    },
    EngineCase("robust-import-refuses-what-is-not-a-sheet") {
        for json in ["", "{}", "[]", "not json", #"{"title": "T"}"#, #"{"title": "T", "content": 5}"#] {
            try expect((try? JSONDecoder().decode(SheetExport.self, from: Data(json.utf8))) == nil,
                       "refused: \(json)")
        }
    },
    EngineCase("robust-import-roundtrip-is-unchanged") {
        let sheet = SheetExport(title: "T", content: "1\n2", isTitleCustom: true,
                                lineIDs: [UUID(), UUID()], references: [], answerDisplay: [],
                                highlights: [])
        let back = try JSONDecoder().decode(SheetExport.self, from: JSONEncoder().encode(sheet))
        try expectEqual(back.title, "T", "title")
        try expectEqual(back.lineIDs ?? [], sheet.lineIDs ?? [], "ids")
        try expectEqual(back.isTitleCustom, true, "custom")
    },
    EngineCase("robust-store-highlight-with-bad-line-keeps-the-others") {
        var sheet = Sheet(title: "T", content: "1\n2")
        sheet.highlights = [LineHighlightPreference(lineID: sheet.lineIDs[1], color: .pink)]
        var object = try JSONSerialization.jsonObject(with: JSONEncoder().encode(sheet)) as! [String: Any]
        object["highlights"] = [["lineID": "x", "color": "blue"]] + (object["highlights"] as! [Any])
        let back = try JSONDecoder().decode(Sheet.self, from: JSONSerialization.data(withJSONObject: object))
        try expectEqual(back.highlights, sheet.highlights, "the readable highlight stays")
    },
    EngineCase("robust-weather-cancelled-waiter-releases-no-slot") {
        let dir = try robustDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let gauge = RobustGauge()
        let refresher = WeatherRefresher(store: WeatherStore(directory: dir),
                                         transport: robustTransport(gauge, delayMs: 200))
        try robustSlots(gauge, limit: WeatherRefresher.maxConcurrentFetches) { i in
            let name = "town" + String(UnicodeScalar(97 + i % 26)!) + String(UnicodeScalar(97 + i / 26)!)
            _ = await refresher.refresh(WeatherQuery.parse("weather in \(name)")!)
        }
    },
    EngineCase("robust-geo-cancelled-waiter-releases-no-slot") {
        let dir = try robustDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let gauge = RobustGauge()
        let refresher = GeoRefresher(store: GeoStore(directory: dir),
                                     transport: robustTransport(gauge, delayMs: 200))
        try robustSlots(gauge, limit: GeoRefresher.maxConcurrentFetches) { i in
            _ = await refresher.refresh(displayPlace: "Town \(i)", placeKey: "town \(i)")
        }
    },
    EngineCase("robust-shared-fetch-survives-the-first-callers-cancellation") {
        let dir = try robustDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let weather = WeatherRefresher(store: WeatherStore(directory: dir),
                                       transport: robustTransport(RobustGauge(), delayMs: 200))
        let geo = GeoRefresher(store: GeoStore(directory: dir),
                               transport: robustTransport(RobustGauge(), delayMs: 200))
        let query = WeatherQuery.parse("weather in London")!
        let got = try robustAwait {
            let first = Task { await weather.refresh(query) }
            let firstGeo = Task { await geo.refresh(displayPlace: "Oslo", placeKey: "oslo") }
            try? await Task.sleep(for: .milliseconds(50))
            let second = Task { await weather.refresh(query) }
            let secondGeo = Task { await geo.refresh(displayPlace: "Oslo", placeKey: "oslo") }
            try? await Task.sleep(for: .milliseconds(50))
            first.cancel()
            firstGeo.cancel()
            return (await second.value, await secondGeo.value)
        }
        try expectClose(got.0?.temperatureCelsius ?? -999, 18.5, 1e-9, "weather")
        try expectClose(got.1?.latitude ?? -999, 10, 1e-9, "geo")
    },
    EngineCase("robust-rates-due-follows-our-own-fetches") {
        let dir = try robustDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let file = dir.appendingPathComponent("payload.json")
        let refresher = RateRefresher(url: file, store: RateStore(directory: dir))
        func due(after seconds: TimeInterval) throws -> Bool {
            try robustAwait { await refresher.isDue(now: Date().addingTimeInterval(seconds)) }
        }
        try expectEqual(try due(after: 0), true, "never fetched")
        _ = try robustAwait { await refresher.refresh() }
        try expectEqual(try due(after: 1), false, "a failure is not retried at once")
        try expectEqual(try due(after: RateRefresher.retryInterval + 5), true, "but soon")
        // The provider publishes once a day: an hours-old publication time
        // must not make every activation fetch again.
        try Data("""
        {"result": "success", "time_last_update_unix": 1724563200,
         "base_code": "USD", "rates": {"USD": 1, "EUR": 0.85}}
        """.utf8).write(to: file)
        _ = try robustAwait { await refresher.refresh() }
        try expectEqual(try due(after: RateRefresher.retryInterval + 5), false, "a success holds")
        try expectEqual(try due(after: RateRefresher.refreshInterval + 5), true, "for an hour")
        try expectEqual(try due(after: -3600), true, "a clock set back postpones nothing")
    },
    EngineCase("robust-statuses-speak-the-app-language") {
        let rates = LineResult.error(message: "Rates unavailable")
        try expectEqual(AnswerDisplay.statusText(for: rates, language: .en), "Rates unavailable")
        try expectEqual(AnswerDisplay.statusText(for: rates, language: .ru), "Курсы недоступны")
        try expectEqual(AnswerDisplay.statusText(for: .brokenToken(line: 4), language: .en), "Line 4")
        try expectEqual(AnswerDisplay.statusText(for: .brokenToken(line: 4), language: .ru), "Строка 4")
        try expectEqual(AnswerDisplay.statusText(for: .error(message: "Invalid expression"),
                                                 language: .ru), nil, "generic errors stay quiet")
        try expectEqual(AnswerDisplay.statusText(for: .number(value: 1, unit: nil), language: .ru), nil)
        for language in AppLanguage.allCases {
            try expect(AnswerDisplay.brokenTokenLabel(line: 12, language: language).contains("12"),
                       "\(language) names the line")
        }
    },
    EngineCase("robust-every-language-has-every-string") {
        let english = Set(L10n.translations[.en]!.keys)
        for language in AppLanguage.allCases {
            try expectEqual(Set(L10n.translations[language]!.keys), english, "\(language)")
        }
    },
    EngineCase("robust-app-wiring") {
        let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent()
        func source(_ path: String) throws -> String {
            try String(contentsOf: root.appendingPathComponent("Sources/NumlexApp/" + path), encoding: .utf8)
        }
        let view = try source("Views/ContentView.swift")
        try expect(view.contains("importFailed = !model.importSheet(from: url)")
                   && view.contains("ImportFailureAlert("), "a failed import is reported")
        try expect(view.contains("RateRefreshTriggers(model: model)"), "rates stay current")
        for path in ["Views/ContentView.swift", "Views/AnswerColumnView.swift",
                     "Editor/NotebookEditor.swift", "Export/ExportDialogView.swift"] {
            let text = try source(path)
            for literal in ["\"Line \\(", "Text(\"Rates unavailable\")", "Text(\"Notebook\")", "Text(\"Regular\")"] {
                try expect(!text.contains(literal), "\(path) shows untranslated \(literal)")
            }
        }
    },
    EngineCase("robust-answers-show-no-binary-noise") {
        try expectEqual(robustAnswer("1 light-year to km"), "9460730472580.8 km")
        try expectEqual(formatDisplayValue(9460730472580.8, decimalPlaces: 10), "9460730472580.8")
        try expectEqual(formatDisplayValue(123456789012.1, decimalPlaces: 10), "123456789012.1")
        try expectEqual(formatDisplayValue(0.1, decimalPlaces: 10), "0.1")
        try expectEqual(formatDisplayValue(1.0 / 3, decimalPlaces: 10), "0.3333333333")
        try expectEqual(formatDisplayValue(2.0 / 3, decimalPlaces: 2), "0.67")
        try expectEqual(formatDisplayValue(1e-7, decimalPlaces: 10), "0.0000001")
        try expectEqual(formatDisplayValue(-1234.5, decimalPlaces: 10), "-1234.5")
    },
    EngineCase("robust-scientific-notation-in-percent-phrases") {
        for (line, plain) in [("5% on $1e3", "5% on $1000"), ("5% off 1e3", "5% off 1000"),
                              ("$5 is what % of $1e3", "$5 is what % of $1000"),
                              ("20% of $1e3 + $5", "20% of $1000 + $5"),
                              ("2.5e-1 as %", "0.25 as %"), ("10% of 1E+2", "10% of 100")] {
            let want = robustAnswer(plain)
            try expect(want != nil, "reference answers: \(plain)")
            try expectEqual(robustAnswer(line), want, line)
        }
    },
]
