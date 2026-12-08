import AppKit
import Carbon.HIToolbox
import NumlexCore
import Observation
import QuartzCore

/// The quick calculator: a menu bar icon and a global shortcut that open a
/// small one-line panel over any app. Typing shows the answer live through
/// `QuickCalculation` (the same evaluation and contexts a sheet uses) and
/// paints the input with the sheet's syntax colors; Return copies the
/// answer and closes the panel, Esc or clicking elsewhere closes it. The
/// panel never activates Numlex, so focus goes straight back to the app
/// the user was in. Nothing here touches sheets or the store; the two
/// preferences live in `AppSettings` and are written only by the Settings
/// page through the model.
@MainActor
final class QuickCalculatorController: NSObject {
    static let shared = QuickCalculatorController()

    /// Set by the app before launch finishes.
    var model: AppModel?

    private var statusItem: NSStatusItem?
    private var panel: QuickCalculatorPanel?
    private let hotKey = GlobalHotKey()
    private var registeredShortcut: QuickCalculatorShortcut = .off
    private var lastResult: QuickCalculationResult = .empty
    /// True while the controller itself places the panel, so only a
    /// user drag counts as a move.
    private var placing = false
    /// The user dragged the panel since it was shown.
    private var movedByUser = false
    /// The center guides drawn while the user drags the panel.
    private let guides = QuickGuideOverlay()
    private var wasSnapped = (x: false, y: false)

    /// Applies the current preferences and keeps them applied.
    func start() {
        GlobalHotKey.onPress = { [weak self] in self?.toggle(anchor: nil) }
        observeSettings()
    }

    private func observeSettings() {
        guard let model else { return }
        withObservationTracking {
            // While Settings records a new shortcut the current one is
            // released, so pressing it again can be recorded.
            apply(icon: model.settings.quickCalculatorMenuBarIcon,
                  shortcut: model.quickShortcutRecording ? .off
                      : model.settings.quickCalculatorShortcut)
        } onChange: { [weak self] in
            Task { @MainActor in self?.observeSettings() }
        }
    }

    private func apply(icon: Bool, shortcut: QuickCalculatorShortcut) {
        if icon, statusItem == nil {
            let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
            if let button = item.button {
                button.image = QuickCalculatorIcon.menuBarImage()
                button.imagePosition = .imageOnly
                button.target = self
                button.action = #selector(statusItemClicked(_:))
                button.sendAction(on: [.leftMouseUp, .rightMouseUp])
            }
            statusItem = item
        } else if !icon, let item = statusItem {
            NSStatusBar.system.removeStatusItem(item)
            statusItem = nil
        }
        statusItem?.button?.setAccessibilityLabel(text("quick.group"))
        if shortcut != registeredShortcut {
            hotKey.unregister()
            registeredShortcut = shortcut
            let ok = hotKey.register(shortcut)
            if model?.quickShortcutUnavailable != !ok { model?.quickShortcutUnavailable = !ok }
        }
    }

    private func text(_ key: String) -> String {
        L10n.t(key, language: model?.settings.language ?? .en)
    }

    // MARK: Menu bar icon

    @objc private func statusItemClicked(_ sender: NSStatusBarButton) {
        let event = NSApp.currentEvent
        let wantsMenu = event?.type == .rightMouseUp
            || event?.modifierFlags.contains(.control) == true
        if wantsMenu {
            showMenu(from: sender)
        } else {
            toggle(anchor: sender)
        }
    }

    private func showMenu(from button: NSStatusBarButton) {
        let menu = NSMenu()
        let open = NSMenuItem(title: text("quick.menu.open"),
                              action: #selector(openFromMenu), keyEquivalent: "")
        open.target = self
        menu.addItem(open)
        let show = NSMenuItem(title: text("quick.menu.showNumlex"),
                              action: #selector(showNumlex), keyEquivalent: "")
        show.target = self
        menu.addItem(show)
        menu.addItem(.separator())
        let quit = NSMenuItem(title: text("quick.menu.quit"),
                              action: #selector(quit), keyEquivalent: "")
        quit.target = self
        menu.addItem(quit)
        menu.popUp(positioning: nil,
                   at: NSPoint(x: 0, y: button.bounds.height + 4), in: button)
    }

    @objc private func openFromMenu() { show(anchor: statusItem?.button) }

    @objc private func showNumlex() {
        closePanel()
        NSApp.activate()
        let windows = CommandWindows.all
        if windows.isEmpty {
            // No notebook window is open: the reopen request makes the
            // app open one, exactly like clicking the Dock icon.
            NSWorkspace.shared.openApplication(at: Bundle.main.bundleURL,
                                               configuration: NSWorkspace.OpenConfiguration())
            return
        }
        for window in windows where window.isMiniaturized { window.deminiaturize(nil) }
        windows.first?.makeKeyAndOrderFront(nil)
    }

    @objc private func quit() { NSApp.terminate(nil) }

    // MARK: Panel

    func toggle(anchor: NSStatusBarButton?) {
        if let panel, panel.isVisible {
            closePanel()
        } else {
            show(anchor: anchor)
        }
    }

    private func show(anchor: NSStatusBarButton?) {
        let panel = self.panel ?? makePanel()
        self.panel = panel
        applyStyle(to: panel)
        placing = true
        panel.setFrameOrigin(origin(for: panel.frame.size, anchor: anchor))
        placing = false
        movedByUser = false
        panel.makeKeyAndOrderFront(nil)
        panel.makeFirstResponder(panel.input)
        panel.input.selectAll(nil)
        refresh(animated: false)
        guard let model else { return }
        Task { @MainActor [weak self] in
            if model.isRatesLoaded {
                await model.refreshRatesIfDue()
            } else {
                await model.loadRates()
            }
            self?.refresh(animated: true)
        }
    }

    /// Hides the panel. With Keep Last Calculation off, the input and
    /// answer are cleared so the next open starts empty.
    private func closePanel() {
        guard let panel else { return }
        // A dragged panel opens at the same place next time (one store
        // write per drag session, at close). Centered panels keep no
        // place: a drag lasts until the panel closes.
        if movedByUser, model?.settings.quickCalculatorPlacement == .remembered,
           let position = QuickCalculatorPosition(
            x: Double(panel.frame.origin.x), y: Double(panel.frame.origin.y)) {
            model?.setQuickCalculatorPosition(position)
        }
        movedByUser = false
        panel.orderOut(nil)
        if model?.settings.quickCalculatorKeepInput == false {
            panel.clear()
            lastResult = .empty
        }
    }

    private func makePanel() -> QuickCalculatorPanel {
        let panel = QuickCalculatorPanel()
        panel.input.delegate = self
        panel.onDragMove = { [weak self, weak panel] proposed in
            guard let self, let panel else { return proposed }
            return self.dragged(panel, to: proposed)
        }
        panel.onDragEnd = { [weak self] in
            self?.guides.hide()
            self?.wasSnapped = (false, false)
        }
        NotificationCenter.default.addObserver(
            self, selector: #selector(panelResignedKey),
            name: NSWindow.didResignKeyNotification, object: panel)
        NotificationCenter.default.addObserver(
            self, selector: #selector(panelMoved),
            name: NSWindow.didMoveNotification, object: panel)
        return panel
    }

    /// A user drag: snaps onto the screen's center lines when close and
    /// shows the guides (with a light haptic tick on each new snap).
    private func dragged(_ panel: QuickCalculatorPanel, to proposed: NSPoint) -> NSPoint {
        let mouse = NSEvent.mouseLocation
        guard let screen = NSScreen.screens.first(where: { $0.frame.contains(mouse) })
                ?? panel.screen ?? NSScreen.main else { return proposed }
        let snap = QuickCalculatorSnap.snap(origin: proposed, panelSize: panel.frame.size,
                                            visibleFrame: screen.visibleFrame)
        if (snap.centeredX && !wasSnapped.x) || (snap.centeredY && !wasSnapped.y) {
            NSHapticFeedbackManager.defaultPerformer.perform(.alignment, performanceTime: .now)
        }
        wasSnapped = (snap.centeredX, snap.centeredY)
        guides.show(on: screen, below: panel,
                    centeredX: snap.centeredX, centeredY: snap.centeredY)
        return snap.origin
    }

    @objc private func panelMoved() {
        if !placing { movedByUser = true }
    }

    @objc private func panelResignedKey() { closePanel() }

    /// The user's notebook font and syntax palette, and the app
    /// language for the placeholder.
    private func applyStyle(to panel: QuickCalculatorPanel) {
        guard let model else { return }
        panel.applyStyle(palette: NotebookPalette(styling: model.settings.styling),
                         placeholder: text("quick.placeholder"))
    }

    /// Centered on the pointer's screen when the user chose Always
    /// Centered; otherwise where the user last dragged it (when that still
    /// fits on a screen), else under the menu bar icon or high on the
    /// pointer's screen.
    private func origin(for size: NSSize, anchor: NSStatusBarButton?) -> NSPoint {
        if model?.settings.quickCalculatorPlacement == .centered {
            let mouse = NSEvent.mouseLocation
            let screen = NSScreen.screens.first { $0.frame.contains(mouse) } ?? NSScreen.main
            let visible = screen?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1440, height: 900)
            return QuickCalculatorPlacement.centeredOrigin(panelSize: size, visibleFrame: visible)
        }
        if let saved = QuickCalculatorPosition.usableOrigin(
            model?.settings.quickCalculatorPosition, panelSize: size,
            visibleFrames: NSScreen.screens.map(\.visibleFrame)) {
            return saved
        }
        if let anchor, let window = anchor.window {
            let item = window.convertToScreen(anchor.convert(anchor.bounds, to: nil))
            let visible = (window.screen ?? NSScreen.main)?.visibleFrame ?? item
            let x = min(max(item.midX - size.width / 2, visible.minX + 8),
                        visible.maxX - size.width - 8)
            return NSPoint(x: x, y: item.minY - size.height - 6)
        }
        let mouse = NSEvent.mouseLocation
        let screen = NSScreen.screens.first { $0.frame.contains(mouse) } ?? NSScreen.main
        let visible = screen?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1440, height: 900)
        return NSPoint(x: visible.midX - size.width / 2,
                       y: visible.maxY - visible.height * 0.22 - size.height)
    }

    /// Re-evaluates the input, repaints its syntax colors and shows the
    /// answer.
    private func refresh(animated: Bool) {
        guard let panel, let model else { return }
        let settings = model.settings
        let line = panel.input.string
        lastResult = QuickCalculation.evaluate(
            line,
            rates: model.rates,
            decimalPlaces: settings.decimalPlaces,
            language: settings.language,
            constants: settings.customConstants,
            weather: model.weatherContext,
            geo: model.geoContext,
            context: model.numberContext,
            unitContext: model.unitContext,
            preferences: settings.temporal,
            financial: model.financialContext,
            presentation: settings.presentation,
            localUnits: model.localUnitContext)
        // Exactly the editor's classifier call (NotebookEditor), so a line
        // is painted the same in the panel and on a sheet.
        let spans = SyntaxClassifier.spans(
            for: QuickCalculation.normalizedLine(line), rates: model.rates,
            decimalPlaces: settings.decimalPlaces,
            constants: settings.customConstants,
            unitContext: model.unitContext,
            financial: model.financialContext)
        panel.input.paint(spans: spans.first ?? [])
        panel.showAnswer(lastResult, animated: animated)
    }

    /// Snapshot harness only: types `text` character by character into a
    /// panel that is never shown, through the same delegate path as real
    /// typing, and returns the panel.
    func typeForSnapshot(_ text: String, appearance: NSAppearance.Name) -> QuickCalculatorPanel {
        let panel = makePanel()
        panel.appearance = NSAppearance(named: appearance)
        self.panel = panel
        applyStyle(to: panel)
        panel.makeFirstResponder(panel.input)
        panel.input.selectAll(nil)
        refresh(animated: false)
        for ch in text {
            guard let event = NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0,
                windowNumber: panel.windowNumber, context: nil,
                characters: String(ch), charactersIgnoringModifiers: String(ch),
                isARepeat: false, keyCode: 0) else { continue }
            panel.sendEvent(event)
        }
        return panel
    }

    private func copyAndClose() {
        guard let copy = lastResult.copyText else {
            panel?.shakeAnswer()
            return
        }
        let pasteboard = NSPasteboard.general
        pasteboard.clearContents()
        pasteboard.setString(copy, forType: .string)
        closePanel()
    }
}

extension QuickCalculatorController: NSTextViewDelegate {
    func textDidChange(_ notification: Notification) {
        refresh(animated: true)
    }

    func textView(_ textView: NSTextView, doCommandBy commandSelector: Selector) -> Bool {
        switch commandSelector {
        case #selector(NSResponder.insertNewline(_:)),
             #selector(NSResponder.insertLineBreak(_:)):
            copyAndClose()
            return true
        case #selector(NSResponder.cancelOperation(_:)):
            closePanel()
            return true
        case #selector(NSResponder.insertTab(_:)),
             #selector(NSResponder.insertBacktab(_:)):
            return true
        default:
            return false
        }
    }

    /// One line only: pasted line breaks become spaces.
    func textView(_ textView: NSTextView, shouldChangeTextIn range: NSRange,
                  replacementString: String?) -> Bool {
        guard let replacementString,
              replacementString.contains(where: { $0.isNewline }) else { return true }
        textView.insertText(QuickCalculation.normalizedLine(replacementString),
                            replacementRange: range)
        return false
    }
}

// MARK: - Panel

/// The floating one-line panel: the input and the right-aligned answer on
/// one editor-colored surface, in the app's own light or dark colors.
/// Non-activating, so typing in it leaves the user's app active.
@MainActor
final class QuickCalculatorPanel: NSPanel {
    let input = QuickInputTextView()
    private let surface = QuickPanelSurface()
    private let scroll = NSScrollView()
    private let answer = QuickAnswerLabel(labelWithString: "")
    private var shownAnswer: String?

    static let size = NSSize(width: 600, height: 60)
    /// The share of the width the answer takes.
    static let answerShare: CGFloat = 0.38
    static let fontSize: CGFloat = 22

    init() {
        super.init(contentRect: NSRect(origin: .zero, size: Self.size),
                   styleMask: [.borderless, .nonactivatingPanel],
                   backing: .buffered, defer: true)
        isFloatingPanel = true
        level = .floating
        hidesOnDeactivate = false
        isReleasedWhenClosed = false
        // Dragging is handled by `drag(from:)` (snapping and guides), not
        // by AppKit's background move.
        isMovableByWindowBackground = false
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .transient, .ignoresCycle]
        backgroundColor = .clear
        isOpaque = false
        hasShadow = true

        surface.frame = NSRect(origin: .zero, size: Self.size)
        surface.autoresizingMask = [.width, .height]
        contentView = surface

        let inputWidth = Self.size.width * (1 - Self.answerShare)
        let lineHeight: CGFloat = 30
        scroll.frame = NSRect(x: 18, y: (Self.size.height - lineHeight) / 2,
                              width: inputWidth - 30, height: lineHeight)
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = false
        scroll.hasHorizontalScroller = false
        scroll.verticalScrollElasticity = .none
        scroll.horizontalScrollElasticity = .none
        input.frame = NSRect(origin: .zero, size: scroll.frame.size)
        input.autoresizingMask = [.height]
        scroll.documentView = input
        surface.addSubview(scroll)

        answer.frame = NSRect(x: inputWidth, y: (Self.size.height - lineHeight) / 2 - 1,
                              width: Self.size.width * Self.answerShare - 18, height: lineHeight)
        answer.alignment = .right
        answer.lineBreakMode = .byTruncatingMiddle
        answer.isSelectable = false
        answer.wantsLayer = true
        answer.textColor = Design.baseText
        surface.addSubview(answer)
    }

    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { false }

    /// Proposed origin → the origin to use (snapping), during a drag.
    var onDragMove: ((NSPoint) -> NSPoint)?
    var onDragEnd: (() -> Void)?

    /// Moves the panel with the pointer until the button is released.
    /// Started by a mouse-down on the margins or the answer (the input
    /// keeps its own clicks).
    func drag(from event: NSEvent) {
        let startMouse = NSEvent.mouseLocation
        let startOrigin = frame.origin
        while let next = nextEvent(matching: [.leftMouseDragged, .leftMouseUp],
                                   until: .distantFuture, inMode: .eventTracking,
                                   dequeue: true) {
            if next.type == .leftMouseUp { break }
            let mouse = NSEvent.mouseLocation
            let proposed = NSPoint(x: startOrigin.x + mouse.x - startMouse.x,
                                   y: startOrigin.y + mouse.y - startMouse.y)
            setFrameOrigin(onDragMove?(proposed) ?? proposed)
        }
        onDragEnd?()
    }

    func applyStyle(palette: NotebookPalette, placeholder: String) {
        surface.needsDisplay = true
        input.palette = palette
        input.font = palette.editorFont(size: Self.fontSize)
        input.placeholder = placeholder
        input.needsDisplay = true
        answer.font = palette.editorFont(size: Self.fontSize, weight: .semibold)
    }

    /// Empties the input and the answer (no animation).
    func clear() {
        input.string = ""
        input.undoManager?.removeAllActions()
        shownAnswer = nil
        answer.stringValue = ""
    }

    /// Shows the answer with the answer column's motion: a new answer
    /// fades in while rising into place (`AnswerAppearance`), a changed
    /// one crossfades (`Motion.answerChange`), a vanished one fades out;
    /// under Reduce Motion every change is an instant swap.
    func showAnswer(_ result: QuickCalculationResult, animated: Bool) {
        let isStatus = result.copyText == nil
        let next = result.display
        answer.textColor = isStatus ? .secondaryLabelColor : Design.baseText
        guard next != shownAnswer else { return }
        let previous = shownAnswer
        shownAnswer = next
        let reduceMotion = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        if animated, !reduceMotion, let layer = answer.layer {
            if previous == nil, next != nil {
                let fade = CABasicAnimation(keyPath: "opacity")
                fade.fromValue = 0
                fade.toValue = 1
                let rise = CABasicAnimation(keyPath: "transform.translation.y")
                rise.fromValue = -AnswerAppearance.rise
                rise.toValue = 0
                let group = CAAnimationGroup()
                group.animations = [fade, rise]
                group.duration = AnswerAppearance.duration
                // The cubic ease-out of `AnswerAppearance.ease`.
                group.timingFunction = CAMediaTimingFunction(controlPoints: 0.33, 1, 0.68, 1)
                layer.add(group, forKey: "answer")
            } else {
                let transition = CATransition()
                transition.type = .fade
                transition.duration = Motion.answerChange
                transition.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
                layer.add(transition, forKey: "answer")
            }
        }
        answer.stringValue = next ?? ""
    }

    /// Return with no answer: a short horizontal shake of the answer strip
    /// instead of copying nothing. Skipped under Reduce Motion.
    func shakeAnswer() {
        guard !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion,
              let layer = answer.layer else { NSSound.beep(); return }
        let shake = CAKeyframeAnimation(keyPath: "transform.translation.x")
        shake.values = [0, -6, 6, -4, 4, 0]
        shake.duration = 0.28
        layer.add(shake, forKey: "shake")
    }
}

/// The answer label. Dragging it moves the panel, like the margins.
@MainActor
final class QuickAnswerLabel: NSTextField {
    override func mouseDown(with event: NSEvent) {
        (window as? QuickCalculatorPanel)?.drag(from: event)
    }
}

/// The panel background: one editor-colored surface with a hairline border
/// and rounded corners. Colors resolve under the panel's own appearance on
/// every draw, so Light and Dark are exact.
@MainActor
final class QuickPanelSurface: NSView {
    static let radius: CGFloat = 14

    override var isFlipped: Bool { false }

    override func mouseDown(with event: NSEvent) {
        (window as? QuickCalculatorPanel)?.drag(from: event)
    }

    override func draw(_ dirtyRect: NSRect) {
        let rect = bounds.insetBy(dx: 0.5, dy: 0.5)
        let shape = NSBezierPath(roundedRect: rect, xRadius: Self.radius, yRadius: Self.radius)
        Design.editorBackground.setFill()
        shape.fill()
        NSColor.separatorColor.setStroke()
        shape.lineWidth = 1
        shape.stroke()
    }
}

/// The one-line input: a plain-text view painted with the sheet's syntax
/// colors (presentation only — the text itself is never changed by the
/// painting) and the app's caret color.
@MainActor
final class QuickInputTextView: NSTextView {
    var palette = NotebookPalette(styling: .defaults)
    var placeholder = "" { didSet { needsDisplay = true } }

    convenience init() {
        self.init(frame: .zero)
        isRichText = false
        importsGraphics = false
        allowsUndo = true
        drawsBackground = false
        isHorizontallyResizable = true
        isVerticallyResizable = false
        maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: 30)
        textContainer?.widthTracksTextView = false
        textContainer?.containerSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: 30)
        textContainer?.lineFragmentPadding = 0
        textContainerInset = NSSize(width: 0, height: 2)
        isAutomaticQuoteSubstitutionEnabled = false
        isAutomaticDashSubstitutionEnabled = false
        isAutomaticTextReplacementEnabled = false
        isAutomaticSpellingCorrectionEnabled = false
        isContinuousSpellCheckingEnabled = false
        isGrammarCheckingEnabled = false
        insertionPointColor = Design.caretColor
        // The panel opens with the last calculation selected; a selection
        // keeps the syntax colors and only gets the selection background
        // (the system default would repaint it in one plain color).
        selectedTextAttributes = [.backgroundColor: NSColor.selectedTextBackgroundColor]
        font = palette.editorFont(size: QuickCalculatorPanel.fontSize)
    }

    /// Repaints the syntax colors for the current text. Skipped while an
    /// input method is composing, exactly like the editor.
    func paint(spans: [SyntaxSpan]) {
        guard let storage = textStorage, !hasMarkedText() else { return }
        let text = storage.string
        let length = (text as NSString).length
        let font = palette.editorFont(size: QuickCalculatorPanel.fontSize)
        storage.beginEditing()
        storage.setAttributes([.font: font, .foregroundColor: Design.baseText],
                              range: NSRange(location: 0, length: length))
        if text.hasPrefix("// ") {
            storage.addAttribute(.foregroundColor, value: palette.comments,
                                 range: NSRange(location: 0, length: length))
        } else if text.hasPrefix("#") {
            storage.addAttribute(.foregroundColor, value: Design.headingMarkerColor,
                                 range: NSRange(location: 0, length: min(1, length)))
            if length > 1 {
                storage.addAttribute(.foregroundColor, value: palette.headings,
                                     range: NSRange(location: 1, length: length - 1))
            }
        } else {
            for span in spans {
                guard span.range.location >= 0, span.range.length > 0,
                      NSMaxRange(span.range) <= length,
                      let color = palette.color(forRole: span.role) else { continue }
                storage.addAttribute(.foregroundColor, value: color, range: span.range)
            }
        }
        storage.endEditing()
        typingAttributes = [.font: font, .foregroundColor: Design.baseText]
    }

    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        guard string.isEmpty, !placeholder.isEmpty else { return }
        let attributes: [NSAttributedString.Key: Any] = [
            .font: palette.editorFont(size: QuickCalculatorPanel.fontSize),
            .foregroundColor: NSColor.placeholderTextColor,
        ]
        (placeholder as NSString).draw(at: textContainerOrigin, withAttributes: attributes)
    }
}

// MARK: - Drag guides

/// The screen-wide overlay that draws the center guides while the panel is
/// dragged: faint dashed lines, turning solid in the accent blue when the
/// panel snaps onto them. Click-through, never key, never in the window
/// cycle.
@MainActor
final class QuickGuideOverlay {
    private var window: NSPanel?
    private let view = GuideView()

    func show(on screen: NSScreen, below panel: NSWindow, centeredX: Bool, centeredY: Bool) {
        let window = self.window ?? makeWindow()
        self.window = window
        if window.frame != screen.frame { window.setFrame(screen.frame, display: false) }
        view.frame = NSRect(origin: .zero, size: screen.frame.size)
        let visible = screen.visibleFrame
        view.center = NSPoint(x: visible.midX - screen.frame.minX,
                              y: visible.midY - screen.frame.minY)
        view.guideArea = visible.offsetBy(dx: -screen.frame.minX, dy: -screen.frame.minY)
        view.snappedX = centeredX
        view.snappedY = centeredY
        view.needsDisplay = true
        if !window.isVisible { window.order(.below, relativeTo: panel.windowNumber) }
    }

    func hide() { window?.orderOut(nil) }

    private func makeWindow() -> NSPanel {
        let w = NSPanel(contentRect: .zero, styleMask: [.borderless, .nonactivatingPanel],
                        backing: .buffered, defer: true)
        w.isFloatingPanel = true
        w.level = .floating
        w.ignoresMouseEvents = true
        w.backgroundColor = .clear
        w.isOpaque = false
        w.hasShadow = false
        w.isReleasedWhenClosed = false
        w.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .transient, .ignoresCycle]
        w.contentView = view
        return w
    }

    private final class GuideView: NSView {
        var center = NSPoint.zero
        var guideArea = NSRect.zero
        var snappedX = false
        var snappedY = false

        override func draw(_ dirtyRect: NSRect) {
            line(from: NSPoint(x: center.x, y: guideArea.minY),
                 to: NSPoint(x: center.x, y: guideArea.maxY), snapped: snappedX)
            line(from: NSPoint(x: guideArea.minX, y: center.y),
                 to: NSPoint(x: guideArea.maxX, y: center.y), snapped: snappedY)
        }

        private func line(from a: NSPoint, to b: NSPoint, snapped: Bool) {
            let path = NSBezierPath()
            path.move(to: a)
            path.line(to: b)
            path.lineWidth = snapped ? 1.5 : 1
            if !snapped { path.setLineDash([6, 5], count: 2, phase: 0) }
            Design.caretColor.withAlphaComponent(snapped ? 0.9 : 0.35).setStroke()
            path.stroke()
        }
    }
}

// MARK: - Menu bar icon

/// The Numlex mark (the `nL` of the app icon) as a menu bar template
/// image: drawn from vector paths, so it is sharp at every scale and macOS
/// tints it for light, dark and highlighted menu bars.
enum QuickCalculatorIcon {
    /// The mark's stroke centerlines in app-icon coordinates (a 512 pt
    /// canvas, y down) and its stroke width there.
    static let strokeWidth: CGFloat = 56

    static func markPath() -> NSBezierPath {
        let path = NSBezierPath()
        // n: up the left stem, round the top-left corner, along the top,
        // then the diagonal down to the right.
        path.move(to: NSPoint(x: 80, y: 346))
        path.line(to: NSPoint(x: 80, y: 238))
        path.curve(to: NSPoint(x: 128, y: 190),
                   controlPoint1: NSPoint(x: 80, y: 212),
                   controlPoint2: NSPoint(x: 102, y: 190))
        path.line(to: NSPoint(x: 156, y: 190))
        path.curve(to: NSPoint(x: 194, y: 210),
                   controlPoint1: NSPoint(x: 172, y: 190),
                   controlPoint2: NSPoint(x: 184, y: 198))
        path.line(to: NSPoint(x: 306, y: 322))
        // L: down the stem, round the bottom-left corner, along the foot.
        path.move(to: NSPoint(x: 364, y: 166))
        path.line(to: NSPoint(x: 364, y: 278))
        path.curve(to: NSPoint(x: 408, y: 318),
                   controlPoint1: NSPoint(x: 364, y: 302),
                   controlPoint2: NSPoint(x: 384, y: 318))
        path.line(to: NSPoint(x: 462, y: 318))
        path.lineCapStyle = .butt
        path.lineJoinStyle = .round
        return path
    }

    /// The mark fitted into `size` points with `inset` on each side.
    static func image(size: NSSize, inset: CGFloat) -> NSImage {
        let image = NSImage(size: size, flipped: true) { rect in
            let mark = markPath()
            let box = NSRect(x: 52, y: 162, width: 438, height: 188) // mark bounds with stroke
            let scale = min((rect.width - inset * 2) / box.width,
                            (rect.height - inset * 2) / box.height)
            var transform = AffineTransform()
            transform.translate(x: (rect.width - box.width * scale) / 2,
                                y: (rect.height - box.height * scale) / 2)
            transform.scale(scale)
            transform.translate(x: -box.minX, y: -box.minY)
            mark.transform(using: transform)
            mark.lineWidth = strokeWidth * scale
            NSColor.black.setStroke()
            mark.stroke()
            return true
        }
        image.isTemplate = true
        return image
    }

    /// The 18 pt status bar image (the standard menu bar glyph height).
    static func menuBarImage() -> NSImage {
        let image = image(size: NSSize(width: 22, height: 18), inset: 1)
        image.accessibilityDescription = "Numlex"
        return image
    }
}

// MARK: - Global shortcut

/// One system-wide shortcut through the Carbon hot key API. It needs no
/// Accessibility permission and never sees other key presses: macOS calls
/// back only when the exact combination is pressed.
@MainActor
final class GlobalHotKey {
    static var onPress: (() -> Void)?

    private var ref: EventHotKeyRef?
    private static var handlerInstalled = false

    /// Registers the shortcut; `false` when another app holds it. `.off`
    /// registers nothing and counts as success.
    func register(_ shortcut: QuickCalculatorShortcut) -> Bool {
        guard let keyCode = shortcut.keyCode, shortcut.isValid else { return true }
        Self.installHandler()
        var flags: UInt32 = 0
        if shortcut.command { flags |= UInt32(cmdKey) }
        if shortcut.option { flags |= UInt32(optionKey) }
        if shortcut.control { flags |= UInt32(controlKey) }
        if shortcut.shift { flags |= UInt32(shiftKey) }
        let id = EventHotKeyID(signature: OSType(0x4E4D_4C58), id: 1) // 'NMLX'
        var newRef: EventHotKeyRef?
        let status = RegisterEventHotKey(UInt32(keyCode), flags, id,
                                         GetApplicationEventTarget(), 0, &newRef)
        guard status == noErr, let newRef else { return false }
        ref = newRef
        return true
    }

    func unregister() {
        if let ref { UnregisterEventHotKey(ref) }
        ref = nil
    }

    private static func installHandler() {
        guard !handlerInstalled else { return }
        handlerInstalled = true
        var spec = EventTypeSpec(eventClass: OSType(kEventClassKeyboard),
                                 eventKind: UInt32(kEventHotKeyPressed))
        InstallEventHandler(GetApplicationEventTarget(), { _, _, _ in
            // Hot key events arrive on the main thread.
            MainActor.assumeIsolated { GlobalHotKey.onPress?() }
            return noErr
        }, 1, &spec, nil, nil)
    }
}

// MARK: - Snapshot harness

/// Renders the quick calculator panel and the menu bar icon to PNG files
/// and exits, enabled ONLY by the launch argument
/// `--quick-calculator-snapshot <dir>` (inert otherwise). It never shows a
/// window, registers no shortcut and adds no menu bar item, so validation
/// can check the light and dark colors without touching global input.
@MainActor
enum QuickCalculatorSnapshot {
    static func runIfRequested(model: AppModel?) -> Bool {
        let args = CommandLine.arguments
        guard let i = args.firstIndex(of: "--quick-calculator-snapshot"),
              args.indices.contains(i + 1), let model else { return false }
        let dir = URL(fileURLWithPath: args[i + 1], isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let samples = ["€120 in USD", "price = 1250 × 1.2", "10 km to mi", ""]
        for (name, appearance) in [("light", NSAppearance.Name.aqua), ("dark", .darkAqua)] {
            for (n, sample) in samples.enumerated() {
                let panel = QuickCalculatorPanel()
                panel.appearance = NSAppearance(named: appearance)
                panel.applyStyle(palette: NotebookPalette(styling: model.settings.styling),
                                 placeholder: L10n.t("quick.placeholder",
                                                     language: model.settings.language))
                panel.input.string = sample
                let result = QuickCalculation.evaluate(
                    sample, rates: Rates(base: "USD", rates: ["USD": 1, "EUR": 0.8]),
                    decimalPlaces: model.settings.decimalPlaces,
                    language: model.settings.language,
                    context: model.numberContext, unitContext: model.unitContext,
                    presentation: model.settings.presentation)
                let spans = SyntaxClassifier.spans(
                    for: sample, rates: Rates(base: "USD", rates: ["USD": 1, "EUR": 0.8]),
                    decimalPlaces: model.settings.decimalPlaces,
                    unitContext: model.unitContext)
                panel.input.paint(spans: spans.first ?? [])
                panel.showAnswer(result, animated: false)
                write(panel.contentView, appearance: appearance,
                      to: dir.appendingPathComponent("panel-\(name)-\(n).png"))
            }
            let typed = QuickCalculatorController.shared.typeForSnapshot(
                "2 + 3 × 4 km in m", appearance: appearance)
            var dump = ""
            typed.input.textStorage?.enumerateAttribute(
                .foregroundColor, in: NSRange(location: 0, length: typed.input.string.utf16.count)) { v, r, _ in
                dump += "\(r.location)-\(NSMaxRange(r)): \((v as? NSColor)?.description ?? "nil")\n"
            }
            try? dump.write(to: dir.appendingPathComponent("typed-\(name).txt"), atomically: true, encoding: .utf8)
            write(typed.contentView, appearance: appearance,
                  to: dir.appendingPathComponent("typed-\(name).png"))
            let iconView = NSImageView(image: QuickCalculatorIcon.menuBarImage())
            iconView.frame = NSRect(x: 0, y: 0, width: 22, height: 18)
            iconView.contentTintColor = appearance == .aqua ? .black : .white
            write(iconView, appearance: appearance,
                  to: dir.appendingPathComponent("icon-\(name).png"), scale: 4)
        }
        return true
    }

    private static func write(_ view: NSView?, appearance: NSAppearance.Name,
                              to url: URL, scale: CGFloat = 2) {
        guard let view else { return }
        NSAppearance(named: appearance)?.performAsCurrentDrawingAppearance {
            view.appearance = NSAppearance(named: appearance)
            view.layoutSubtreeIfNeeded()
            let size = view.bounds.size
            guard let rep = NSBitmapImageRep(
                bitmapDataPlanes: nil, pixelsWide: Int(size.width * scale),
                pixelsHigh: Int(size.height * scale), bitsPerSample: 8,
                samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0) else { return }
            rep.size = size
            view.cacheDisplay(in: view.bounds, to: rep)
            try? rep.representation(using: .png, properties: [:])?.write(to: url)
        }
    }
}

// MARK: - Shortcut key names

/// The name Settings shows for a recorded key: a symbol for the special
/// keys, `F1`…`F20`, otherwise the character the key types on an
/// ASCII-capable layout (so ⌥⌘N reads N even with a Russian layout).
@MainActor
enum QuickShortcutKeyName {
    static let special: [UInt16: String] = [
        49: "Space", 36: "↩", 76: "⌤", 48: "⇥", 51: "⌫", 117: "⌦", 53: "⎋",
        123: "←", 124: "→", 125: "↓", 126: "↑",
        115: "↖", 119: "↘", 116: "⇞", 121: "⇟",
        122: "F1", 120: "F2", 99: "F3", 118: "F4", 96: "F5", 97: "F6", 98: "F7",
        100: "F8", 101: "F9", 109: "F10", 103: "F11", 111: "F12", 105: "F13",
        107: "F14", 113: "F15", 106: "F16", 64: "F17", 79: "F18", 80: "F19", 90: "F20",
    ]

    static func label(for event: NSEvent) -> String? {
        if let name = special[event.keyCode] { return name }
        if let char = asciiCharacter(keyCode: event.keyCode) { return char }
        let typed = (event.charactersIgnoringModifiers ?? "").uppercased()
        guard let first = typed.unicodeScalars.first,
              !CharacterSet.controlCharacters.contains(first) else { return nil }
        return typed
    }

    private static func asciiCharacter(keyCode: UInt16) -> String? {
        guard let source = TISCopyCurrentASCIICapableKeyboardLayoutInputSource()?.takeRetainedValue(),
              let raw = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData) else {
            return nil
        }
        let data = Unmanaged<CFData>.fromOpaque(raw).takeUnretainedValue() as Data
        var deadKeys: UInt32 = 0
        var chars = [UniChar](repeating: 0, count: 4)
        var length = 0
        let status = data.withUnsafeBytes { buffer -> OSStatus in
            guard let layout = buffer.baseAddress?.assumingMemoryBound(to: UCKeyboardLayout.self) else {
                return OSStatus(paramErr)
            }
            return UCKeyTranslate(layout, keyCode, UInt16(kUCKeyActionDisplay), 0,
                                  UInt32(LMGetKbdType()), OptionBits(kUCKeyTranslateNoDeadKeysBit),
                                  &deadKeys, chars.count, &length, &chars)
        }
        guard status == noErr, length > 0 else { return nil }
        let text = String(utf16CodeUnits: chars, count: length).uppercased()
        guard let first = text.unicodeScalars.first,
              !CharacterSet.controlCharacters.contains(first),
              !CharacterSet.whitespaces.contains(first) else { return nil }
        return text
    }
}
