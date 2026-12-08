import AppKit
import NumlexCore
import SwiftUI

/// The open notebook windows, so a menu command acts in exactly one.
@MainActor
enum CommandWindows {
    private static let windows = NSHashTable<NSWindow>.weakObjects()

    static func register(_ window: NSWindow) { windows.add(window) }

    static func unregister(_ window: NSWindow) { windows.remove(window) }

    /// The open notebook windows (the quick calculator's Show Numlex).
    static var all: [NSWindow] { windows.allObjects }

    /// Whether `window` answers the current menu command. A sheet (the
    /// export dialog) belongs to the window it is attached to.
    static func owns(_ window: NSWindow?) -> Bool {
        guard let window else { return false }
        // Identity, not `windowNumber`: a window that was never ordered in
        // has no number of its own yet.
        func id(_ w: NSWindow) -> Int { ObjectIdentifier(w).hashValue }
        func owner(_ w: NSWindow?) -> Int? { w.map { id($0.sheetParent ?? $0) } }
        let target = WindowCommandRouting.target(
            registered: windows.allObjects.map(id).sorted(),
            key: owner(NSApp.keyWindow),
            main: owner(NSApp.mainWindow),
            frontToBack: NSApp.orderedWindows.map(id))
        return target == id(window)
    }
}

/// Holds the window a ContentView lives in. A reference, not view state:
/// attaching never invalidates the view.
@MainActor
final class CommandWindowBox {
    weak var window: NSWindow?
}

/// Reports the hosting window to the box and to `CommandWindows`.
struct CommandWindowReader: NSViewRepresentable {
    let box: CommandWindowBox

    func makeNSView(context: Context) -> NSView { ReaderView(box: box) }

    func updateNSView(_ view: NSView, context: Context) {}

    private final class ReaderView: NSView {
        let box: CommandWindowBox

        init(box: CommandWindowBox) {
            self.box = box
            super.init(frame: .zero)
        }

        required init?(coder: NSCoder) { nil }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            if let old = box.window, old !== window { CommandWindows.unregister(old) }
            box.window = window
            if let window { CommandWindows.register(window) }
        }
    }
}

/// Tells the user, once, that the store could not be opened normally.
struct StoreIssueAlert: ViewModifier {
    let model: AppModel

    func body(content: Content) -> some View {
        let language = model.settings.language
        content.alert(
            L10n.t(title, language: language),
            isPresented: Binding(get: { model.storeIssue != nil },
                                 set: { if !$0 { model.storeIssue = nil } })) {
            Button(L10n.t("export.ok", language: language)) { model.storeIssue = nil }
        } message: {
            Text(message(language))
        }
    }

    private var title: String {
        if case .unreadable? = model.storeIssue { return "store.unreadable.title" }
        return "store.recovered.title"
    }

    private func message(_ language: AppLanguage) -> String {
        guard case .recovered(let backup)? = model.storeIssue else {
            return L10n.t("store.unreadable.message", language: language)
        }
        return L10n.t("store.recovered.message", language: language)
            .replacingOccurrences(of: "{file}", with: backup.path)
    }
}

/// Tells the user that the chosen file was not imported.
struct ImportFailureAlert: ViewModifier {
    @Binding var isPresented: Bool
    let language: AppLanguage

    func body(content: Content) -> some View {
        content.alert(L10n.t("import.failed.title", language: language),
                      isPresented: $isPresented) {
            Button(L10n.t("export.ok", language: language)) {}
        } message: {
            Text(L10n.t("import.failed.message", language: language))
        }
    }
}

/// Keeps the currency table current while the app stays open: whenever
/// the app becomes active, and every few minutes in between. The refresher
/// decides whether a fetch is due, so any number of windows costs one.
struct RateRefreshTriggers: ViewModifier {
    let model: AppModel
    private static let checkInterval: Duration = .seconds(300)

    func body(content: Content) -> some View {
        content
            .onReceive(NotificationCenter.default.publisher(
                for: NSApplication.didBecomeActiveNotification)) { _ in
                Task { @MainActor in await model.refreshRatesIfDue() }
            }
            .task {
                while !Task.isCancelled {
                    try? await Task.sleep(for: Self.checkInterval)
                    guard !Task.isCancelled else { return }
                    await model.refreshRatesIfDue()
                }
            }
    }
}
