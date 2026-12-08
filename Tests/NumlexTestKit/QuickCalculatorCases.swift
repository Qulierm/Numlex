import Foundation
import NumlexCore

// MARK: - Quick calculator
//
// The one-line panel evaluates through the same `resolveSheet` pass and
// copies the same text as the answer column's Copy Answer. Its two
// preferences are additive store keys with failure-proof defaults.

private let quickRates = Rates(base: "USD", rates: ["USD": 1, "EUR": 0.8])

private func quick(_ input: String, rates: Rates = quickRates,
                   language: AppLanguage = .en) -> QuickCalculationResult {
    QuickCalculation.evaluate(input, rates: rates, decimalPlaces: 10, language: language)
}

/// What the answer column's Copy Answer gives for the same line.
private func sheetCopy(_ line: String, rates: Rates = quickRates) -> String? {
    let resolved = resolveSheet(content: line, lineIDs: [UUID()], references: [],
                                rates: rates, decimalPlaces: 10)
    guard let result = resolved.lines.first?.result else { return nil }
    return AnswerDisplay.text(for: result, decimalPlaces: 10, context: .legacy)
}

private func appSource(_ path: String) throws -> String {
    let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    return try String(contentsOf: root.appendingPathComponent("Sources/NumlexApp/" + path),
                      encoding: .utf8)
}

public let quickCalculatorCases: [EngineCase] = [
    EngineCase("quick-arithmetic") {
        let r = quick("2 + 3 × 4")
        try expectEqual(r.copyText, "14")
        try expectEqual(r.display, "14")
    },
    EngineCase("quick-currency-matches-the-sheet") {
        for line in ["€120 in USD", "120 EUR in USD", "120 euro in dollars"] {
            let r = quick(line)
            try expect(r.copyText != nil, "\(line) has an answer")
            try expectEqual(r.copyText, sheetCopy(line), "same text as a sheet line")
            try expect(r.copyText?.contains("150") == true,
                       "120 EUR at 0.8 is 150 USD: \(r.copyText ?? "nil")")
        }
    },
    EngineCase("quick-units-match-the-sheet") {
        for line in ["10 km to mi", "3 h 20 min in min", "20% of 350", "sqrt(16)"] {
            let r = quick(line)
            try expect(r.copyText != nil, "\(line) has an answer")
            try expectEqual(r.copyText, sheetCopy(line), line)
        }
    },
    EngineCase("quick-empty-and-blank-input-show-nothing") {
        try expectEqual(quick(""), .empty)
        try expectEqual(quick("   "), .empty)
    },
    EngineCase("quick-prose-shows-nothing-and-copies-nothing") {
        let r = quick("hello there")
        try expectEqual(r.copyText, nil)
    },
    EngineCase("quick-line-breaks-become-one-line") {
        try expectEqual(QuickCalculation.normalizedLine("2 +\n3\r\n+ 1"), "2 + 3 + 1")
        try expectEqual(quick("2 +\n3").copyText, "5")
    },
    EngineCase("quick-long-input-is-capped") {
        let long = String(repeating: "1 + ", count: 2_000) + "1"
        try expectEqual(QuickCalculation.normalizedLine(long).count, QuickCalculation.maxInputLength)
        _ = quick(long) // must return, never stall or trap
    },
    EngineCase("quick-status-is-shown-but-never-copied") {
        let r = quick("€5 in $", rates: Rates(base: "USD", rates: [:]), language: .ru)
        if let display = r.display {
            try expectEqual(r.copyText, nil, "a status (\(display)) is not copied")
        }
    },
    EngineCase("quick-uses-global-constants") {
        let constants = [UserConstant(name: "rent", expression: "1200")]
        let r = QuickCalculation.evaluate("rent / 3", rates: quickRates, decimalPlaces: 10,
                                          language: .en, constants: constants)
        try expectEqual(r.copyText, "400")
    },

    // MARK: Preferences

    EngineCase("quick-numbers-get-their-color") {
        // The panel paints with the editor's classifier call: plain
        // numbers are numbers, alone and in an assignment.
        for (line, count) in [("5", 1), ("1250", 1), ("2 + 3", 2), ("price = 1250 × 1.2", 2)] {
            let spans = SyntaxClassifier.spans(for: line, rates: quickRates, decimalPlaces: 10).first ?? []
            try expectEqual(spans.filter { $0.role == .number }.count, count, line)
        }
    },
    EngineCase("quick-answer-rise-follows-the-fade") {
        try expectEqual(AnswerAppearance.riseOffset(opacity: 0), AnswerAppearance.rise)
        try expectEqual(AnswerAppearance.riseOffset(opacity: 1), 0)
        try expectEqual(AnswerAppearance.riseOffset(opacity: 0.5), AnswerAppearance.rise / 2)
        try expectEqual(AnswerAppearance.riseOffset(opacity: 2), 0, "clamped")
    },
    EngineCase("quick-position-is-kept-only-when-it-fits") {
        let screen = CGRect(x: 0, y: 0, width: 1440, height: 875)
        let size = CGSize(width: 600, height: 60)
        let inside = QuickCalculatorPosition(x: 100, y: 500)
        try expectEqual(QuickCalculatorPosition.usableOrigin(inside, panelSize: size, visibleFrames: [screen]),
                        CGPoint(x: 100, y: 500))
        let offscreen = QuickCalculatorPosition(x: 1200, y: 500) // sticks out on the right
        try expectEqual(QuickCalculatorPosition.usableOrigin(offscreen, panelSize: size, visibleFrames: [screen]), nil)
        let second = CGRect(x: 1440, y: 0, width: 1920, height: 1080)
        try expect(QuickCalculatorPosition.usableOrigin(QuickCalculatorPosition(x: 1600, y: 300),
                                                        panelSize: size, visibleFrames: [screen, second]) != nil,
                   "a place on a second display is kept while it is attached")
        try expectEqual(QuickCalculatorPosition.usableOrigin(nil, panelSize: size, visibleFrames: [screen]), nil)
        try expect(QuickCalculatorPosition(x: .nan, y: 0) == nil, "non-finite is rejected")
    },
    EngineCase("quick-placement-centers-and-decodes") {
        try expectEqual(QuickCalculatorPlacement.centeredOrigin(
            panelSize: CGSize(width: 600, height: 60),
            visibleFrame: CGRect(x: 0, y: 25, width: 1440, height: 875)),
            CGPoint(x: 420, y: 433))
        try expectEqual(QuickCalculatorPlacement.centeredOrigin(
            panelSize: CGSize(width: 600, height: 60),
            visibleFrame: CGRect(x: 1440, y: 0, width: 1920, height: 1080)),
            CGPoint(x: 2100, y: 510), "the second display's own center")
        try expectEqual(AppSettings.defaults.quickCalculatorPlacement, .remembered)
        try expectEqual(QuickCalculatorPlacement.resolve("centered"), .centered)
        try expectEqual(QuickCalculatorPlacement.resolve("middle"), .remembered)
        try expectEqual(QuickCalculatorPlacement.resolve(nil), .remembered)
        var settings = AppSettings.defaults
        settings.quickCalculatorPlacement = .centered
        let back = try JSONDecoder().decode(AppSettings.self, from: JSONEncoder().encode(settings))
        try expectEqual(back.quickCalculatorPlacement, .centered)
        for language in AppLanguage.allCases {
            for key in ["quick.placement", "quick.placementCap",
                        "quick.placement.remembered", "quick.placement.centered"] {
                let value = L10n.t(key, language: language)
                try expect(!value.isEmpty && value != key, "\(language) \(key)")
            }
        }
    },
    EngineCase("quick-position-decodes-tolerantly") {
        func decode(_ value: String) throws -> QuickCalculatorPosition? {
            let json = """
            {"decimalPlaces":7,"fontSizeKey":"ts","language":"en","sheetName":"S",
             "lineNumbers":false,"fontColor":"white","quickCalculatorPosition":\(value)}
            """
            return try JSONDecoder().decode(AppSettings.self, from: Data(json.utf8)).quickCalculatorPosition
        }
        try expectEqual(try decode(#"{"x":12.5,"y":300}"#), QuickCalculatorPosition(x: 12.5, y: 300))
        try expectEqual(try decode(#""left""#), nil)
        try expectEqual(try decode(#"{"x":1}"#), nil)
        try expectEqual(AppSettings.defaults.quickCalculatorPosition, nil)
        var settings = AppSettings.defaults
        settings.quickCalculatorPosition = QuickCalculatorPosition(x: 40, y: 700)
        let back = try JSONDecoder().decode(AppSettings.self, from: JSONEncoder().encode(settings))
        try expectEqual(back.quickCalculatorPosition, QuickCalculatorPosition(x: 40, y: 700))
    },
    EngineCase("quick-shortcut-any-combination") {
        let d = QuickCalculatorShortcut.default
        try expectEqual(d.keyCode, 45, "⌥⌘N is the N key")
        try expectEqual(d.symbols, "⌥⌘N")
        try expect(d.isValid, "the default is valid")
        let all = QuickCalculatorShortcut(keyCode: 0, command: true, option: true,
                                          control: true, shift: true, keyLabel: "A")
        try expectEqual(all.symbols, "⌃⌥⇧⌘A", "standard glyph order")
        try expectEqual(QuickCalculatorShortcut(keyCode: 49, control: true, keyLabel: "Space").symbols, "⌃Space")
        try expect(QuickCalculatorShortcut(keyCode: 96, keyLabel: "F5").isValid, "a bare function key is allowed")
        try expect(!QuickCalculatorShortcut(keyCode: 0, keyLabel: "A").isValid, "a bare letter would swallow typing")
        try expect(!QuickCalculatorShortcut(keyCode: 0, shift: true, keyLabel: "A").isValid, "Shift alone is not enough")
        try expect(!QuickCalculatorShortcut(keyCode: 0, command: true, keyLabel: "").isValid, "a label is required")
        try expectEqual(QuickCalculatorShortcut.off.symbols, nil)
        try expect(QuickCalculatorShortcut.off.isOff && QuickCalculatorShortcut.off.isValid, "off registers nothing")
    },
    EngineCase("quick-shortcut-storage") {
        func decode(_ value: String) throws -> QuickCalculatorShortcut {
            let json = """
            {"decimalPlaces":7,"fontSizeKey":"ts","language":"en","sheetName":"S",
             "lineNumbers":false,"fontColor":"white","quickCalculatorShortcut":\(value)}
            """
            return try JSONDecoder().decode(AppSettings.self, from: Data(json.utf8)).quickCalculatorShortcut
        }
        // Earlier fixed choices still read.
        try expectEqual(try decode(#""optionSpace""#).symbols, "⌥Space")
        try expectEqual(try decode(#""shiftCommandSpace""#).symbols, "⇧⌘Space")
        try expectEqual(try decode(#""commandOptionN""#), .default)
        let offDecoded = try decode(#""off""#)
        try expect(offDecoded.isOff, "off stays off")
        // Recorded shortcuts round-trip, including off.
        for shortcut in [QuickCalculatorShortcut(keyCode: 2, option: true, control: true, keyLabel: "D"),
                         QuickCalculatorShortcut.off, QuickCalculatorShortcut.default] {
            var settings = AppSettings.defaults
            settings.quickCalculatorShortcut = shortcut
            let back = try JSONDecoder().decode(AppSettings.self, from: JSONEncoder().encode(settings))
            try expectEqual(back.quickCalculatorShortcut, shortcut)
        }
        // Unreadable or invalid values fall back to ⌥⌘N.
        try expectEqual(try decode(#""hyperSpace""#), .default)
        try expectEqual(try decode(#"{"keyCode":0,"key":"A"}"#), .default, "a bare letter is refused")
        try expectEqual(try decode(#"{"keyCode":"x"}"#), .default)
        try expectEqual(try decode("17"), .default)
    },
    EngineCase("quick-snap-to-screen-center") {
        let screen = CGRect(x: 0, y: 25, width: 1440, height: 875)
        let size = CGSize(width: 600, height: 60)
        let near = QuickCalculatorSnap.snap(origin: CGPoint(x: 428, y: 300), panelSize: size, visibleFrame: screen)
        try expectEqual(near.origin, CGPoint(x: 420, y: 300), "close to the vertical center → snaps")
        try expect(near.centeredX && !near.centeredY, "only the vertical guide")
        let both = QuickCalculatorSnap.snap(origin: CGPoint(x: 411, y: 440), panelSize: size, visibleFrame: screen)
        try expectEqual(both.origin, CGPoint(x: 420, y: 433))
        try expect(both.centeredX && both.centeredY, "both guides")
        let free = QuickCalculatorSnap.snap(origin: CGPoint(x: 100, y: 100), panelSize: size, visibleFrame: screen)
        try expectEqual(free.origin, CGPoint(x: 100, y: 100), "far away moves freely")
        try expect(!free.centeredX && !free.centeredY, "no guide snapped")
    },
    EngineCase("quick-legacy-store-gets-defaults") {
        let json = """
        {"sheets":[],"selectedIndex":0,
         "settings":{"decimalPlaces":7,"fontSizeKey":"ts","language":"ru",
                     "sheetName":"S","lineNumbers":false,"fontColor":"white"},
         "version":2}
        """
        let payload = try JSONDecoder().decode(StorePayload.self, from: Data(json.utf8))
        try expectEqual(payload.version, 2, "store version unchanged")
        try expectEqual(payload.settings.quickCalculatorMenuBarIcon, true)
        try expectEqual(payload.settings.quickCalculatorShortcut, .default)
        try expectEqual(payload.settings.quickCalculatorKeepInput, true)
        try expectEqual(AppSettings.defaults.quickCalculatorKeepInput, true)
        try expectEqual(AppSettings.defaults.quickCalculatorMenuBarIcon, true)
        try expectEqual(AppSettings.defaults.quickCalculatorShortcut, .default)
    },
    EngineCase("quick-malformed-values-fall-back-independently") {
        let json = """
        {"sheets":[],"selectedIndex":0,
         "settings":{"decimalPlaces":7,"fontSizeKey":"ts","language":"en",
                     "sheetName":"S","lineNumbers":false,"fontColor":"white",
                     "quickCalculatorMenuBarIcon":"yes","quickCalculatorShortcut":"hyperSpace",
                     "commandN":"newWindow"},
         "version":2}
        """
        let payload = try JSONDecoder().decode(StorePayload.self, from: Data(json.utf8))
        try expectEqual(payload.settings.quickCalculatorMenuBarIcon, true, "wrong type falls back")
        try expectEqual(payload.settings.quickCalculatorShortcut, .default, "unknown raw falls back")
        try expectEqual(payload.settings.commandN, .newWindow, "other keys are untouched")
    },
    EngineCase("quick-preferences-round-trip") {
        var settings = AppSettings.defaults
        settings.quickCalculatorMenuBarIcon = false
        settings.quickCalculatorShortcut = .off
        settings.quickCalculatorKeepInput = false
        let back = try JSONDecoder().decode(AppSettings.self,
                                            from: JSONEncoder().encode(settings))
        try expectEqual(back.quickCalculatorMenuBarIcon, false)
        try expectEqual(back.quickCalculatorShortcut, .off)
        try expectEqual(back.quickCalculatorKeepInput, false)
        try expectEqual(back, settings)
    },
    EngineCase("quick-every-language-names-the-feature") {
        let keys = ["quick.group", "quick.menuBarIcon", "quick.menuBarIconCap", "quick.shortcut",
                    "quick.shortcutCap", "quick.shortcut.off", "quick.shortcut.recording", "quick.shortcut.recordHint", "quick.shortcut.clear", "quick.keepInput", "quick.keepInputCap", "quick.shortcutUnavailable",
                    "quick.placeholder", "quick.menu.open", "quick.menu.showNumlex", "quick.menu.quit"]
        for language in AppLanguage.allCases {
            for key in keys {
                let value = L10n.t(key, language: language)
                try expect(!value.isEmpty && value != key, "\(language) \(key)")
            }
        }
    },
    EngineCase("quick-app-wiring") {
        let app = try appSource("NumlexApp.swift")
        try expect(app.contains("QuickCalculatorController.shared.start()"), "started at launch")
        try expect(app.contains("QuickCalculatorController.shared.model = _model.wrappedValue"), "shares the one model")
        let controller = try appSource("QuickCalculatorController.swift")
        try expect(controller.contains("QuickCalculation.evaluate("), "uses the core evaluation")
        try expect(controller.contains(".nonactivatingPanel"), "never activates Numlex")
        try expect(controller.contains("copyText"), "copies only a real answer")
        try expect(controller.contains("SyntaxClassifier.spans(")
                   && controller.contains("palette.color(forRole:"),
                   "the input uses the sheet's syntax colors")
        try expect(!controller.contains("context: model.numberContext,\n            unitContext: model.unitContext,\n            financial: model.financialContext)"),
                   "the panel's classifier call matches the editor's (no number context)")
        try expect(controller.contains("AnswerAppearance.rise")
                   && controller.contains("Motion.answerChange"),
                   "the panel answer moves like the answer column")
        let column = try appSource("Views/AnswerColumnView.swift")
        let motion = try appSource("Views/AnswerAppearanceMotion.swift")
        try expect(column.contains(".modifier(AnswerAppearanceMotion(appearing: isAppearing(line)))")
                   && motion.contains("rise = AnswerAppearance.rise")
                   && motion.contains("duration: AnswerAppearance.duration"),
                   "a new answer in the column fades and rises as one SwiftUI animation")
        let model = try appSource("AppModel.swift")
        try expect(model.contains("if Set(opacities.keys) != Set(answerOpacities.keys)"),
                   "the appearance tick republishes only when the running set changes")
        try expect(controller.contains("(window as? QuickCalculatorPanel)?.drag(from: event)")
                   && controller.contains("isMovableByWindowBackground = false"),
                   "the panel is dragged by its margins and answer through the snapping drag")
        try expect(controller.contains("QuickCalculatorSnap.snap(")
                   && controller.contains("guides.show(on: screen")
                   && controller.contains("self?.guides.hide()")
                   && controller.contains("w.ignoresMouseEvents = true"),
                   "dragging shows click-through center guides and snaps to them")
        try expect(controller.contains("model.quickShortcutRecording ? .off"),
                   "the current shortcut is released while a new one is recorded")
        try expect(controller.contains("if !placing { movedByUser = true }")
                   && controller.contains("model?.setQuickCalculatorPosition(position)")
                   && controller.contains("QuickCalculatorPosition.usableOrigin("),
                   "a dragged panel reopens where it was left, if that still fits")
        try expect(controller.contains("quickCalculatorPlacement == .centered")
                   && controller.contains("QuickCalculatorPlacement.centeredOrigin(")
                   && controller.contains("quickCalculatorPlacement == .remembered,"),
                   "Always Centered opens in the middle and keeps no dragged place")
        try expect(controller.contains("selectedTextAttributes = [.backgroundColor:"),
                   "a selected calculation keeps its syntax colors")
        try expect(controller.contains("accessibilityDisplayShouldReduceMotion"),
                   "answer animation honours Reduce Motion")
        try expect(controller.contains("image.isTemplate = true"),
                   "the menu bar icon is a template image")
        try expect(controller.contains("Design.editorBackground")
                   && !controller.contains("Design.answerSurfaceColor("),
                   "the panel is one surface in the app's own light and dark colors")
        try expect(controller.contains("quickCalculatorKeepInput == false")
                   && controller.contains("panel.clear()"),
                   "closing clears the input when Keep Last Calculation is off")

        let settings = try appSource("Views/SettingsView.swift")
        try expect(settings.contains("model.setQuickCalculatorMenuBarIcon(")
                   && settings.contains("model.setQuickCalculatorShortcut("),
                   "Settings write through the model")
        try expect(settings.contains("model.setQuickCalculatorKeepInput("),
                   "the keep switch writes through the model")
        try expect(settings.contains("QuickShortcutRecorder(model: model")
                   && settings.contains("guard shortcut.isValid else { NSSound.beep(); return }")
                   && settings.contains("NSEvent.removeMonitor(monitor)"),
                   "Settings records any valid combination and cleans up its monitor")
    },
]
