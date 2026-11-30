import Foundation
import NumlexCore

// Data-safety regressions: the input pipeline must never change what a
// typed line means, break a linked answer, move a line's identity, or
// overwrite a store it could not read.

private let dsMarker = String(answerTokenMarker)
private let dsRates = Rates(base: "USD", rates: ["USD": 1, "EUR": 0.5])
private let dsNow = Date(timeIntervalSince1970: 1_790_000_000)
private var dsCalendar: Calendar {
    var c = Calendar(identifier: .gregorian)
    c.timeZone = TimeZone(identifier: "UTC")!
    return c
}

/// A headless mirror of the editor's edit pipeline: announce the edit,
/// apply it, run the format pass for `.content` edits, reconcile line
/// identity and markers with the exact map, remap the caret.
private struct DSEditor {
    var content: String
    var lineIDs: [UUID]
    var refs: [AnswerReference]
    var caret: Int
    var context: NumberFormatContext = .legacy

    init(_ content: String = "", tokenSourceLine: Int? = nil,
         context: NumberFormatContext = .legacy) {
        self.content = content
        self.context = context
        lineIDs = content.components(separatedBy: "\n").map { _ in UUID() }
        refs = []
        caret = (content as NSString).length
        guard let source = tokenSourceLine else { return }
        let ns = content as NSString
        for i in 0..<ns.length where ns.character(at: i) == answerTokenMarkerUTF16 {
            refs.append(AnswerReference(sourceLineID: lineIDs[source],
                                        labelLine: source + 1, location: i))
        }
    }

    mutating func edit(_ range: NSRange, _ replacement: String) {
        let intermediate = (content as NSString).replacingCharacters(in: range, with: replacement)
        var final = intermediate
        var map: [Int]?
        var newCaret = range.location + (replacement as NSString).length
        if EditIntent(replacement: replacement) == .content {
            let pass = InputFormatting.formatDocument(intermediate, prefs: .defaults,
                                                      rates: dsRates, context: context)
            if pass.text != intermediate {
                final = pass.text
                map = pass.map
                newCaret = pass.map[newCaret]
            }
        }
        let r = LineIdentity.reconcile(
            oldContent: content, oldLineIDs: lineIDs, oldReferences: refs,
            newContent: final,
            edit: NotebookEdit(range: range, replacement: replacement, formatMap: map))
        content = final
        lineIDs = r.lineIDs
        refs = r.references
        caret = newCaret
    }

    mutating func type(_ text: String) {
        for ch in text { edit(NSRange(location: caret, length: 0), String(ch)) }
    }

    var lines: [SheetLine] {
        resolveSheet(content: content, lineIDs: lineIDs, references: refs, rates: dsRates,
                     decimalPlaces: 10, now: dsNow, calendar: dsCalendar,
                     context: context).lines
    }
}

private func dsRaw(_ text: String, context: NumberFormatContext = .legacy) -> LineResult? {
    resolveSheet(content: text, lineIDs: text.components(separatedBy: "\n").map { _ in UUID() },
                 references: [], rates: dsRates, decimalPlaces: 10, now: dsNow,
                 calendar: dsCalendar, context: context).lines.last?.result
}

private func dsTempDir() throws -> URL {
    let dir = FileManager.default.temporaryDirectory
        .appendingPathComponent("numlex-datasafety-\(UUID().uuidString)", isDirectory: true)
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    return dir
}

private let dsWest = NumberFormatContext.resolve(
    RegionalNumberPreferences(region: .westernEurope, convertForeignOnPaste: false,
                              showThousandsSeparator: true, useCompactNotation: false))

/// Every line here must mean the same thing typed as it does raw.
private let dsTypedLines = [
    "max(1000,2000)", "max(1000, 2000)", "min(1500,2500)", "sum(1000,2000,3000)",
    "sum(1,2345)", "round(12345.678,2)", "log(1000, 10)",
    "median of 1000, 2000", "count of 1000,2000,3000",
    "8 >> 1", "1 << 4", "8>>1", "0xFF >> 4", "1 << 2 | 1",
    "May 5, 2026 + 43 days", "5 May 2026 + 43 days", "February 28, 2026 + 1 day",
    "Easter 2027 + 2 days",
    "1700000000 to date", "1733823083000 to date", "2019-04-01T15:30:00 to date",
    "2019-04-01T15:30:00+02:00 to date", "2019-04-01T15:30:00Z as timestamp",
    "1000 kg/m³ to g/L", "1 g/cm³ to kg/m³", "60 km/h to mph", "5 m/s² in ft/s²",
    "8 L/100km to US mpg",
    "$500/workday × 4 weeks", "1 us ton-force to N", "1.542839e+17 m to km",
    "$1,000 after 2 years at -5%", "20/200 %", "y = 20/200 %",
    "time in UTC+5", "10:30 + 2 hours", "$1000 after 3 years at 7%",
    "100 + 10%", "-5 + 3", "5 * -3", "12345 + 1", "price = $1200",
    "x = 1000", "if 2 > 1 then 1000 else 2000", "15% of $200 + $50",
]

public let dataSafetyCases: [EngineCase] = [
    // MARK: The format pass never changes a line's meaning

    EngineCase("data-safety-typed-lines-keep-their-meaning") {
        var failures: [String] = []
        for line in dsTypedLines {
            var e = DSEditor()
            e.type(line)
            if e.lines.last?.result != dsRaw(line) {
                failures.append("[\(line)] typed as [\(e.content)]: "
                    + "\(String(describing: e.lines.last?.result)) != \(String(describing: dsRaw(line)))")
            }
        }
        try expect(failures.isEmpty, failures.joined(separator: "\n    "))
    },
    EngineCase("data-safety-pasted-lines-keep-their-meaning") {
        var failures: [String] = []
        for context in [NumberFormatContext.legacy, dsWest] {
            for line in dsTypedLines {
                let raw = dsRaw(line, context: context)
                if case .error? = raw { continue }
                let pass = InputFormatting.formatDocument(line, prefs: .defaults,
                                                          rates: dsRates, context: context)
                let formatted = dsRaw(pass.text, context: context)
                if formatted != raw {
                    failures.append("[\(line)] -> [\(pass.text)]: \(String(describing: formatted))")
                }
            }
        }
        try expect(failures.isEmpty, failures.joined(separator: "\n    "))
    },
    EngineCase("data-safety-format-pass-is-a-fixed-point") {
        // The pass runs over the WHOLE document on every keystroke, so a
        // line that is not a fixed point keeps mutating while the user
        // types somewhere else.
        var failures: [String] = []
        for context in [NumberFormatContext.legacy, dsWest] {
            for line in dsTypedLines + ["1000,2000", "1.234.57", "2026.1", "1 234 567",
                                        "// 2026 budget", "x = max(1000,2000) + 1"] {
                let once = InputFormatting.formatDocument(line, prefs: .defaults,
                                                          rates: dsRates, context: context).text
                let twice = InputFormatting.formatDocument(once, prefs: .defaults,
                                                           rates: dsRates, context: context).text
                if once != twice { failures.append("[\(line)] -> [\(once)] -> [\(twice)]") }
            }
        }
        try expect(failures.isEmpty, failures.joined(separator: "\n    "))
    },
    EngineCase("data-safety-typing-elsewhere-never-rewrites-a-finished-line") {
        var e = DSEditor()
        e.type("max(1000,2000)\n5 + 5\n7")
        try expectEqual(e.lines[0].result, .number(value: 2000, unit: nil),
                        "the call still has two arguments: [\(e.content)]")
        try expectEqual(e.lines[1].result, .number(value: 10, unit: nil))
    },
    EngineCase("data-safety-comments-titles-and-headings-are-never-formatted") {
        for line in ["// 2026 budget", "// 10", "// 1000 + 2", "//1000", "# 2026 plan",
                     "# 1000+2", "---"] {
            var e = DSEditor()
            e.type(line)
            try expectEqual(e.content, line, "typed verbatim")
            let pass = InputFormatting.formatDocument(line, prefs: .defaults)
            try expectEqual(pass.text, line, "pasted verbatim")
        }
        var e = DSEditor()
        e.type("// 2026 budget")
        try expectEqual(e.lines[0].result, .title("2026 budget"), "the title survives")
    },
    EngineCase("data-safety-formatting-still-formats") {
        // The guards reject harmful rewrites only.
        for (src, want) in [("1+1", "1 + 1"), ("12345+1", "12,345 + 1"), ("3*3", "3 × 3"),
                            ("5x5", "5 × 5"), ("$12345", "$12,345"), ("today+3 days", "today + 3 days"),
                            ("1,0000", "10,000"), ("10 - -3", "10 - -3"),
                            ("a-1", "a - 1")] {
            let text = InputFormatting.formatDocument(
                (src == "a-1" ? "a = 5\n" : "") + src, prefs: .defaults).text
            try expectEqual(text.components(separatedBy: "\n").last, want, "format \(src)")
        }
    },
    EngineCase("data-safety-sheet-commands-and-tags-survive") {
        for line in ["total last 1000", "total", "subtotal", "x = subtotal", "total of #food",
                     "10 #q-1", "12+3 #my-tag", "1000 #food"] {
            var e = DSEditor()
            e.type(line)
            let before = SheetLineAnalysis.parse(line), after = SheetLineAnalysis.parse(e.content)
            try expectEqual(after.tags.map(\.key), before.tags.map(\.key), "[\(line)] -> [\(e.content)]")
            let raw = resolveSheet(content: "5\n" + line, lineIDs: [UUID(), UUID()], references: [],
                                   rates: dsRates, decimalPlaces: 10, now: dsNow, calendar: dsCalendar)
            let typed = resolveSheet(content: "5\n" + e.content, lineIDs: [UUID(), UUID()],
                                     references: [], rates: dsRates, decimalPlaces: 10, now: dsNow,
                                     calendar: dsCalendar)
            try expectEqual(typed.lines[1].result, raw.lines[1].result, "[\(line)] -> [\(e.content)]")
            try expectEqual(typed.lines[1].metadata, raw.lines[1].metadata, "[\(line)] kind of row")
        }
    },
    EngineCase("data-safety-grouped-epoch-is-accepted") {
        for (line, context) in [("1,700,000,000 to date", NumberFormatContext.legacy),
                                ("1.700.000.000 to date", dsWest)] {
            try expectEqual(dsRaw(line, context: context), dsRaw("1700000000 to date"),
                            "grouped epoch \(line)")
        }
        // Malformed groups stay out of the lane.
        for line in ["1,70,000 to date", "1,7000 to date", ",700 to date"] {
            if case .dateTime? = dsRaw(line) {
                throw CaseFailure(message: "malformed grouping read as an epoch: \(line)")
            }
        }
    },

    // MARK: Linked answers survive the format pass

    EngineCase("data-safety-typing-before-a-token-keeps-its-link") {
        for (typed, want) in [("5+", 12.0), ("2*", 14), ("1000 + ", 1007), ("x=", 7), ("10-", 3)] {
            var e = DSEditor("7\n\(dsMarker)", tokenSourceLine: 0)
            e.caret = 2
            e.type(typed)
            try expectEqual(e.refs.count, 1, "link kept after typing '\(typed)': [\(e.content)]")
            guard let v = e.lines[1].result.rawNumericValue else {
                throw CaseFailure(message: "'\(typed)' -> \(e.lines[1].result)")
            }
            try expectClose(v, want, 1e-9, "value after '\(typed)'")
        }
    },
    EngineCase("data-safety-formatting-a-line-keeps-its-tokens") {
        // Editing line 1 re-spaces a non-canonical token line 2.
        for tokenLine in ["10+\(dsMarker)", "x=\(dsMarker)*2", "\(dsMarker)+\(dsMarker)",
                          "  \(dsMarker)  +  1", "5  *\(dsMarker)"] {
            var e = DSEditor("7\n\(tokenLine)", tokenSourceLine: 0)
            let count = e.refs.count
            e.caret = 1
            e.type("5")
            try expectEqual(e.refs.count, count, "tokens on [\(tokenLine)] -> [\(e.content)]")
            let ns = e.content as NSString
            for r in e.refs {
                try expectEqual(ns.character(at: r.location), answerTokenMarkerUTF16, "on a marker")
            }
            try expectEqual(Set(e.refs.map(\.location)).count, count, "distinct markers")
        }
    },
    EngineCase("data-safety-format-maps-land-markers-on-markers") {
        for line in ["x=\(dsMarker)*1000", "1000+\(dsMarker)", "5  \(dsMarker)+1",
                     "a  \(dsMarker)  +  1", "$5+\(dsMarker)", "x \(dsMarker)= 5 43 days"] {
            let pass = InputFormatting.formatDocument(line, prefs: .defaults)
            let a = line as NSString, b = pass.text as NSString
            for p in 0..<a.length where a.character(at: p) == answerTokenMarkerUTF16 {
                try expectEqual(b.character(at: min(pass.map[p], b.length - 1)),
                                answerTokenMarkerUTF16, "[\(line)] -> [\(pass.text)]")
            }
            try expect(zip(pass.map, pass.map.dropFirst()).allSatisfy { $0 <= $1 },
                       "map stays monotone for [\(line)]")
            try expectEqual(pass.map.last, b.length, "map end")
        }
    },

    // MARK: Line identity follows the real edit

    EngineCase("data-safety-deleting-one-of-two-equal-lines") {
        var e = DSEditor("5\n5\n\(dsMarker) + 1", tokenSourceLine: 1)
        let kept = e.lineIDs[1]
        e.edit(NSRange(location: 0, length: 2), "")
        try expectEqual(e.lineIDs.first, kept, "the surviving line keeps its own ID")
        try expectEqual(e.lines.last?.result, .number(value: 6, unit: nil), "the link is alive")
    },
    EngineCase("data-safety-inserting-an-equal-line-above") {
        var e = DSEditor("5\n\(dsMarker) + 1", tokenSourceLine: 0)
        let source = e.lineIDs[0]
        e.edit(NSRange(location: 0, length: 0), "5\n")
        try expectEqual(e.lineIDs[1], source, "the original line moved down with its ID")
        try expect(e.lineIDs[0] != source, "the pasted line is new")
    },
    EngineCase("data-safety-return-keeps-the-line-that-keeps-the-text") {
        var top = DSEditor("5\n6")
        let five = top.lineIDs[0]
        top.edit(NSRange(location: 0, length: 0), "\n")
        try expectEqual(top.lineIDs[1], five, "Return at a line start pushes the line down")
        var end = DSEditor("5\n6")
        let first = end.lineIDs[0]
        end.edit(NSRange(location: 1, length: 0), "\n")
        try expectEqual(end.lineIDs[0], first, "Return at a line end leaves the line")
        var mid = DSEditor("10 + 20\n6")
        let split = mid.lineIDs[0]
        mid.edit(NSRange(location: 3, length: 0), "\n")
        try expectEqual(mid.lineIDs[0], split, "a split keeps the first part")
    },
    EngineCase("data-safety-untouched-lines-never-lose-identity") {
        // Deterministic pseudo-random edits over highly repetitive lines.
        var seed: UInt64 = 0x9E37_79B9_7F4A_7C15
        func next(_ bound: Int) -> Int {
            seed = seed &* 6_364_136_223_846_793_005 &+ 1_442_695_040_888_963_407
            return Int((seed >> 33) % UInt64(bound))
        }
        let pool = ["1", "2", "12", "5", "", "10 + 2", "x = 1"]
        let inserts = ["", "", "1", "\n", "5\n", "\n5", "2\n2", "\n\n"]
        for _ in 0..<6_000 {
            let old = (0..<(2 + next(5))).map { _ in pool[next(pool.count)] }
            let content = old.joined(separator: "\n")
            let length = (content as NSString).length
            let location = next(length + 1)
            let range = NSRange(location: location, length: min(next(5), length - location))
            let replacement = inserts[next(inserts.count)]
            let new = (content as NSString).replacingCharacters(in: range, with: replacement)
            let ids = old.map { _ in UUID() }
            let r = LineIdentity.reconcile(oldContent: content, oldLineIDs: ids, oldReferences: [],
                                           newContent: new,
                                           edit: NotebookEdit(range: range, replacement: replacement))
            let newCount = new.components(separatedBy: "\n").count
            try expectEqual(r.lineIDs.count, newCount, "one ID per line")
            try expectEqual(Set(r.lineIDs).count, newCount, "IDs stay unique")
            let delta = newCount - old.count
            var start = 0
            for (i, line) in old.enumerated() {
                let end = start + (line as NSString).length
                if end < range.location {
                    try expectEqual(r.lineIDs[i], ids[i], "line above the edit, \(old) \(range) \(replacement)")
                } else if start > NSMaxRange(range) {
                    try expectEqual(r.lineIDs[i + delta], ids[i],
                                    "line below the edit, \(old) \(range) \([replacement])")
                }
                start = end + 1
            }
        }
    },
    EngineCase("data-safety-replaced-tokens-never-stack-on-one-marker") {
        let ids = [UUID(), UUID(), UUID()]
        let old = "1\n2\n\(dsMarker) + \(dsMarker)"
        let refs = [AnswerReference(sourceLineID: ids[0], labelLine: 1, location: 4),
                    AnswerReference(sourceLineID: ids[1], labelLine: 2, location: 8)]
        let range = NSRange(location: 4, length: 5)
        let r = LineIdentity.reconcile(
            oldContent: old, oldLineIDs: ids, oldReferences: refs,
            newContent: (old as NSString).replacingCharacters(in: range, with: dsMarker),
            edit: NotebookEdit(range: range, replacement: dsMarker))
        try expect(r.references.count <= 1, "one marker carries at most one reference")
        // A fresh reference registered at an occupied marker replaces it.
        let fresh = AnswerReference(sourceLineID: ids[1], labelLine: 2, location: 4)
        let merged = Sheet.registerReferences([fresh], into: r.references, content: "1\n2\n\(dsMarker)")
        try expectEqual(merged, [fresh], "the pasted link wins")
    },

    // MARK: The store is never overwritten unread

    EngineCase("data-safety-store-open-missing-and-healthy") {
        let dir = try dsTempDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let missing = Persistence.open(in: dir)
        try expect(missing.payload == nil && missing.issue == nil, "a new install has no issue")
        try expectEqual(missing.mayWrite, true)
        try expect(Persistence.save(StorePayload(sheets: [Sheet(title: "A", content: "1 + 1")],
                                                 selectedIndex: 0, settings: .defaults, version: 2),
                                    to: dir), "save reports success")
        let healthy = Persistence.open(in: dir)
        try expectEqual(healthy.payload?.sheets.map(\.content), ["1 + 1"])
        try expect(healthy.issue == nil, "a healthy store has no issue")
        try expectEqual(try FileManager.default.contentsOfDirectory(atPath: dir.path), ["store.json"],
                        "opening a healthy store writes nothing")
    },
    EngineCase("data-safety-one-bad-sheet-keeps-the-others-and-the-original") {
        let dir = try dsTempDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        var settings = AppSettings.defaults
        settings.language = .de
        Persistence.save(StorePayload(sheets: [Sheet(title: "A", content: "1 + 1"),
                                               Sheet(title: "B", content: "2 + 2"),
                                               Sheet(title: "C", content: "3 + 3")],
                                      selectedIndex: 2, settings: settings, version: 2), to: dir)
        let url = Persistence.storeURL(in: dir)
        var json = try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as! [String: Any]
        var sheets = json["sheets"] as! [[String: Any]]
        sheets[1]["createdAt"] = "not a date"
        json["sheets"] = sheets
        let damaged = try JSONSerialization.data(withJSONObject: json)
        try damaged.write(to: url)

        let opened = Persistence.open(in: dir)
        try expectEqual(opened.payload?.sheets.map(\.title), ["A", "C"], "readable sheets survive")
        try expectEqual(opened.payload?.settings.language, .de, "readable settings survive")
        guard case .recovered(let backup)? = opened.issue else {
            throw CaseFailure(message: "expected a recovery issue, got \(String(describing: opened.issue))")
        }
        try expectEqual(try Data(contentsOf: backup), damaged, "the original bytes are preserved")
        try expectEqual(opened.mayWrite, true, "saving is safe once the original is preserved")
        // A relaunch before any save must not pile up copies.
        _ = Persistence.open(in: dir)
        let backups = try FileManager.default.contentsOfDirectory(atPath: dir.path)
            .filter { $0.hasPrefix("store-backup-") }
        try expectEqual(backups.count, 1, "identical bytes are backed up once")
    },
    EngineCase("data-safety-garbage-and-bad-settings-are-preserved") {
        for bytes in [Data([0x00, 0xFF, 0x13, 0x37]), Data("{}".utf8), Data(),
                      Data("{\"sheets\":[{\"broken\":1}]}".utf8)] {
            let dir = try dsTempDir()
            defer { try? FileManager.default.removeItem(at: dir) }
            try bytes.write(to: Persistence.storeURL(in: dir))
            let opened = Persistence.open(in: dir)
            try expect(opened.payload == nil, "nothing readable")
            guard case .recovered(let backup)? = opened.issue else {
                throw CaseFailure(message: "expected a backup for \(bytes.count) bytes")
            }
            try expectEqual(try Data(contentsOf: backup), bytes, "bytes preserved")
        }
        // Damaged settings never cost the sheets.
        let dir = try dsTempDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        Persistence.save(StorePayload(sheets: [Sheet(title: "A", content: "1")], selectedIndex: 0,
                                      settings: .defaults, version: 2), to: dir)
        let url = Persistence.storeURL(in: dir)
        var json = try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as! [String: Any]
        var settings = json["settings"] as! [String: Any]
        settings["language"] = "tlh"
        json["settings"] = settings
        try JSONSerialization.data(withJSONObject: json).write(to: url)
        try expectEqual(Persistence.open(in: dir).payload?.sheets.map(\.title), ["A"])
    },
    EngineCase("data-safety-unpreservable-store-blocks-writing") {
        // The damaged original cannot be copied (read-only directory) and
        // an unreadable file is never replaced: saving stays off.
        let fm = FileManager.default
        let dir = try dsTempDir()
        defer {
            try? fm.setAttributes([.posixPermissions: 0o700], ofItemAtPath: dir.path)
            try? fm.removeItem(at: dir)
        }
        try Data("damaged".utf8).write(to: Persistence.storeURL(in: dir))
        try fm.setAttributes([.posixPermissions: 0o500], ofItemAtPath: dir.path)
        let readOnly = Persistence.open(in: dir)
        try expectEqual(readOnly.issue, .unreadable, "no copy could be made")
        try expectEqual(readOnly.mayWrite, false, "writes are blocked")
        try fm.setAttributes([.posixPermissions: 0o700], ofItemAtPath: dir.path)

        let locked = try dsTempDir()
        defer { try? fm.removeItem(at: locked) }
        let url = Persistence.storeURL(in: locked)
        try Data("{}".utf8).write(to: url)
        try fm.setAttributes([.posixPermissions: 0o000], ofItemAtPath: url.path)
        let unreadable = Persistence.open(in: locked)
        try expectEqual(unreadable.issue, .unreadable, "the file could not be read")
        try expectEqual(unreadable.mayWrite, false, "and is never replaced")
    },
    EngineCase("data-safety-store-issue-strings-exist-in-every-locale") {
        for language in AppLanguage.allCases {
            for key in ["store.recovered.title", "store.recovered.message",
                        "store.unreadable.title", "store.unreadable.message"] {
                try expect(L10n.translations[language]?[key]?.isEmpty == false, "\(language) \(key)")
            }
            try expect(L10n.t("store.recovered.message", language: language).contains("{file}"),
                       "\(language) names the preserved file")
        }
    },

    // MARK: A menu command acts exactly once

    EngineCase("data-safety-one-window-owns-a-menu-command") {
        let route = WindowCommandRouting.target
        try expectEqual(route([1, 2], 2, 1, [1, 2]), 2, "the key window wins")
        try expectEqual(route([1, 2], 9, 1, [2, 1]), 1, "then the main window")
        try expectEqual(route([1, 2], 9, nil, [9, 2, 1]), 2, "then the frontmost notebook")
        try expectEqual(route([1, 2], nil, nil, []), 1, "then the first registered")
        try expectEqual(route([], 1, 1, [1]), nil, "no notebook window, no command")
        // Whatever the state, exactly one registered window answers.
        for key in [nil, 1, 2, 9] as [Int?] {
            for main in [nil, 1, 2, 9] as [Int?] {
                let owner = route([1, 2], key, main, [9, 2, 1])
                try expectEqual([1, 2].filter { $0 == owner }.count, 1, "key \(String(describing: key))")
            }
        }
    },
    EngineCase("data-safety-app-wiring-contracts") {
        let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent()
        func source(_ path: String) throws -> String {
            try String(contentsOf: root.appendingPathComponent(path), encoding: .utf8)
        }
        let view = try source("Sources/NumlexApp/Views/ContentView.swift")
        for name in ["newSheet", "importSheet", "exportSheet", "exportSheetPDF", "printSheet",
                     "deleteSheet", "applyHighlight"] {
            guard let r = view.range(of: "publisher(for: .\(name)))") else {
                throw CaseFailure(message: "missing receiver \(name)")
            }
            try expect(view[r.upperBound...].prefix(120).contains("guard ownsMenuCommands"),
                       "\(name) acts in exactly one window")
        }
        let model = try source("Sources/NumlexApp/AppModel.swift")
        try expect(model.contains("Persistence.open()") && !model.contains("Persistence.load()"),
                   "the model opens the store through the guarded path")
        try expect(model.contains("guard storeMayWrite else { return }"), "persist is gated")
        try expect(model.contains("Sheet.registerReferences("), "pasted links replace, never stack")
        let editor = try source("Sources/NumlexApp/Editor/NotebookEditor.swift")
        try expect(!editor.contains("replaceCharacters(in: selectedRange()"),
                   "every paste goes through the delegate pipeline")
    },
]
