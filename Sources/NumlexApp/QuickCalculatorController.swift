import AppKit
import Carbon.HIToolbox
import NumlexCore
import Observation

/// The quick calculator: a menu bar icon and a global shortcut that open a
/// small one-line panel over any app. Typing shows the answer live through
/// `QuickCalculation` (the same evaluation and contexts a sheet uses);
/// Return copies the answer and closes the panel, Esc or clicking elsewhere
/// closes it. The panel never activates Numlex, so focus goes straight back
/// to the app the user was in. Nothing here touches sheets or the store;
/// the two preferences live in `AppSettings` and are written only by the
/// Settings page through the model.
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

    /// Applies the current preferences and keeps them applied.
    func start() {
        GlobalHotKey.onPress = { [weak self] in self?.toggle(anchor: nil) }
        observeSettings()
    }

    private func observeSettings() {
        guard let model else { return }
        withObservationTracking {
            apply(icon: model.settings.quickCalculatorMenuBarIcon,
                  shortcut: model.settings.quickCalculatorShortcut)
        } onChange: { [weak self] in
            Task { @MainActor in self?.observeSettings() }
        }
    }

    private func apply(icon: Bool, shortcut: QuickCalculatorShortcut) {
        if icon, statusItem == nil {
            let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
            if let button = item.button {
                let image = NSImage(systemSymbolName: "plus.forwardslash.minus",
                                    accessibilityDescription: nil)
                image?.isTemplate = true
                button.image = image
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
        for window in windows {
            if window.isMiniaturized { window.deminiaturize(nil) }
        }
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
        panel.field.placeholderString = text("quick.placeholder")
        panel.setFrameOrigin(origin(for: panel.frame.size, anchor: anchor))
        panel.makeKeyAndOrderFront(nil)
        panel.makeFirstResponder(panel.field)
        panel.field.currentEditor()?.selectAll(nil)
        refreshAnswer()
        guard let model else { return }
        Task { @MainActor [weak self] in
            if model.isRatesLoaded {
                await model.refreshRatesIfDue()
            } else {
                await model.loadRates()
            }
            self?.refreshAnswer()
        }
    }

    private func closePanel() {
        panel?.orderOut(nil)
    }

    private func makePanel() -> QuickCalculatorPanel {
        let panel = QuickCalculatorPanel()
        panel.field.delegate = self
        NotificationCenter.default.addObserver(
            self, selector: #selector(panelResignedKey),
            name: NSWindow.didResignKeyNotification, object: panel)
        return panel
    }

    @objc private func panelResignedKey() { closePanel() }

    /// Under the menu bar icon, or high on the screen with the pointer.
    private func origin(for size: NSSize, anchor: NSStatusBarButton?) -> NSPoint {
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

    private func refreshAnswer() {
        guard let panel, let model else { return }
        let settings = model.settings
        lastResult = QuickCalculation.evaluate(
            panel.field.stringValue,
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
        panel.showAnswer(lastResult)
    }

    private func copyAndClose() {
        guard let copy = lastResult.copyText else { return }
        let pasteboard = NSPasteboard.general
        pasteboard.clearContents()
        pasteboard.setString(copy, forType: .string)
        closePanel()
    }
}

extension QuickCalculatorController: NSTextFieldDelegate {
    func controlTextDidChange(_ obj: Notification) {
        refreshAnswer()
    }

    func control(_ control: NSControl, textView: NSTextView,
                 doCommandBy commandSelector: Selector) -> Bool {
        switch commandSelector {
        case #selector(NSResponder.insertNewline(_:)):
            copyAndClose()
            return true
        case #selector(NSResponder.cancelOperation(_:)):
            closePanel()
            return true
        default:
            return false
        }
    }
}

/// The floating one-line panel. Non-activating, so typing in it leaves the
/// app the user was in active.
@MainActor
final class QuickCalculatorPanel: NSPanel {
    let field = NSTextField()
    private let answer = NSTextField(labelWithString: "")

    static let size = NSSize(width: 580, height: 58)

    init() {
        super.init(contentRect: NSRect(origin: .zero, size: Self.size),
                   styleMask: [.borderless, .nonactivatingPanel],
                   backing: .buffered, defer: true)
        isFloatingPanel = true
        level = .floating
        hidesOnDeactivate = false
        isReleasedWhenClosed = false
        isMovableByWindowBackground = true
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .transient, .ignoresCycle]
        backgroundColor = .clear
        isOpaque = false
        hasShadow = true

        let background = NSVisualEffectView(frame: NSRect(origin: .zero, size: Self.size))
        background.material = .popover
        background.blendingMode = .behindWindow
        background.state = .active
        background.wantsLayer = true
        background.layer?.cornerRadius = 14
        background.layer?.masksToBounds = true
        background.autoresizingMask = [.width, .height]
        contentView = background

        field.isBordered = false
        field.drawsBackground = false
        field.focusRingType = .none
        field.font = .systemFont(ofSize: 22)
        field.lineBreakMode = .byTruncatingHead
        field.cell?.isScrollable = true
        field.cell?.wraps = false
        field.translatesAutoresizingMaskIntoConstraints = false

        answer.font = .systemFont(ofSize: 22, weight: .semibold)
        answer.textColor = .labelColor
        answer.alignment = .right
        answer.lineBreakMode = .byTruncatingMiddle
        answer.isSelectable = false
        answer.translatesAutoresizingMaskIntoConstraints = false
        answer.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        answer.setContentHuggingPriority(.required, for: .horizontal)
        field.setContentCompressionResistancePriority(.defaultHigh, for: .horizontal)

        background.addSubview(field)
        background.addSubview(answer)
        NSLayoutConstraint.activate([
            field.leadingAnchor.constraint(equalTo: background.leadingAnchor, constant: 18),
            field.centerYAnchor.constraint(equalTo: background.centerYAnchor),
            answer.leadingAnchor.constraint(greaterThanOrEqualTo: field.trailingAnchor, constant: 12),
            answer.trailingAnchor.constraint(equalTo: background.trailingAnchor, constant: -18),
            answer.centerYAnchor.constraint(equalTo: background.centerYAnchor),
            answer.widthAnchor.constraint(lessThanOrEqualTo: background.widthAnchor, multiplier: 0.55),
            field.widthAnchor.constraint(greaterThanOrEqualToConstant: 180),
        ])
    }

    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { false }

    func showAnswer(_ result: QuickCalculationResult) {
        guard let display = result.display else {
            answer.stringValue = ""
            return
        }
        // A status (no copyable answer) reads quieter than an answer.
        answer.stringValue = result.copyText == nil ? display : "= " + display
        answer.textColor = result.copyText == nil ? .secondaryLabelColor : .labelColor
    }
}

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
        guard let m = shortcut.modifiers else { return true }
        Self.installHandler()
        var flags: UInt32 = 0
        if m.command { flags |= UInt32(cmdKey) }
        if m.option { flags |= UInt32(optionKey) }
        if m.shift { flags |= UInt32(shiftKey) }
        let id = EventHotKeyID(signature: OSType(0x4E4D_4C58), id: 1) // 'NMLX'
        var newRef: EventHotKeyRef?
        let status = RegisterEventHotKey(UInt32(kVK_Space), flags, id,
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
