import AppKit

@main
@MainActor
final class WorkspaceLauncher: NSObject, NSApplicationDelegate {
    private var forwarder: Process?
    private var keepAlive: FileHandle?
    private var workspace: Process?
    private var progress: NSPanel?

    static func main() {
        let app = NSApplication.shared
        let launcher = WorkspaceLauncher()
        app.delegate = launcher
        app.mainMenu = menu()
        app.setActivationPolicy(.regular)
        withExtendedLifetime(launcher) { app.run() }
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.activate()
        if CommandLine.arguments.dropFirst().elementsEqual(["--invite-from-stdin"]) {
            let data = try? FileHandle.standardInput.read(upToCount: 4103)
            let key = data.flatMap { String(data: $0, encoding: .utf8) }?
                .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            if Self.isKey(key) {
                connect(key, remember: true)
            } else {
                showKeyPrompt(detail: "Enter the full workspace key.")
            }
        } else if !NSEvent.modifierFlags.contains(.option), let key = WorkspaceKey.load(), Self.isKey(key) {
            connect(key, remember: false)
        } else {
            showKeyPrompt()
        }
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        if let workspace, workspace.isRunning {
            NSRunningApplication(processIdentifier: workspace.processIdentifier)?.activate()
            return false
        }
        return true
    }

    func applicationWillTerminate(_ notification: Notification) {
        if let workspace, workspace.isRunning { workspace.terminate() }
        stopForwarder()
    }

    private static func menu() -> NSMenu {
        let menu = NSMenu()
        let app = NSMenu(title: "Subtract")
        app.addItem(withTitle: "Quit Subtract", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        let edit = NSMenu(title: "Edit")
        edit.addItem(withTitle: "Paste", action: #selector(NSText.paste(_:)), keyEquivalent: "v")
        edit.addItem(withTitle: "Select All", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a")
        for submenu in [app, edit] {
            let item = NSMenuItem()
            item.submenu = submenu
            menu.addItem(item)
        }
        return menu
    }

    private func showKeyPrompt(detail: String = "") {
        var message = detail
        while true {
            let alert = NSAlert()
            let field = NSSecureTextField(frame: CGRect(x: 0, y: 0, width: 325, height: 24))
            field.setAccessibilityLabel("Workspace key")
            alert.messageText = "Enter workspace key"
            alert.informativeText = message
            alert.accessoryView = field
            alert.addButton(withTitle: "Connect")
            alert.addButton(withTitle: "Quit")
            alert.window.initialFirstResponder = field
            guard alert.runModal() == .alertFirstButtonReturn else { NSApp.terminate(nil); return }
            let key = field.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
            if Self.isKey(key) {
                connect(key, remember: true)
                return
            }
            message = "Enter the full workspace key."
        }
    }

    private func connect(_ key: String, remember: Bool) {
        let child = Process()
        let input = Pipe()
        let output = Pipe()
        child.executableURL = Bundle.main.bundleURL.appendingPathComponent("Contents/MacOS/workspace-forwarder")
        child.standardInput = input
        child.standardOutput = output
        child.standardError = FileHandle.nullDevice
        do {
            try child.run()
            forwarder = child
            keepAlive = input.fileHandleForWriting
            try keepAlive?.write(contentsOf: Data((key + "\n").utf8))
        } catch {
            stopForwarder()
            DispatchQueue.main.async { self.showKeyPrompt(detail: "Subtract couldn’t start the connection.") }
            return
        }

        showProgress()
        let reader = output.fileHandleForReading
        DispatchQueue.global(qos: .userInitiated).async { [self] in
            let response = WorkspaceLauncher.readResponse(reader)
            DispatchQueue.main.async {
                guard self.forwarder === child else { return }
                self.progress?.close()
                self.progress = nil
                self.finishConnection(response, key: key, remember: remember)
            }
        }
    }

    private static func isKey(_ key: String) -> Bool {
        guard key.hasPrefix("swp1_"), (6...4101).contains(key.utf8.count) else { return false }
        return key.utf8.dropFirst(5).allSatisfy {
            (65...90).contains($0) || (97...122).contains($0) || (48...57).contains($0) || $0 == 45 || $0 == 95
        }
    }

    nonisolated private static func readResponse(_ file: FileHandle) -> String {
        var bytes = Data()
        for _ in 0..<32 {
            guard let byte = try? file.read(upToCount: 1), !byte.isEmpty else { break }
            if byte.first == 10 { return String(decoding: bytes, as: UTF8.self) }
            bytes.append(byte)
        }
        return ""
    }

    private func finishConnection(_ response: String, key: String, remember: Bool) {
        guard let port = UInt16(response), port > 0 else {
            stopForwarder()
            let detail = response == "invalid-key" ? "This workspace key is invalid." : "Subtract couldn’t reach your workspace."
            showKeyPrompt(detail: detail)
            return
        }
        if remember && !WorkspaceKey.save(key) {
            let alert = NSAlert()
            alert.messageText = "Workspace key wasn’t saved"
            alert.informativeText = "You can connect now and enter your key again next time."
            alert.addButton(withTitle: "Continue")
            alert.runModal()
        }

        let app = Process()
        app.executableURL = Bundle.main.bundleURL.appendingPathComponent(
            "Contents/Helpers/Subtract Workspace.app/Contents/MacOS/subtract-workspace"
        )
        app.arguments = ["--endpoint", "http://127.0.0.1:\(port)"]
        app.terminationHandler = { _ in
            DispatchQueue.main.async { NSApp.terminate(nil) }
        }
        do {
            try app.run()
            workspace = app
            NSApp.setActivationPolicy(.accessory)
        } catch {
            stopForwarder()
            showKeyPrompt(detail: "Subtract couldn’t open the workspace app.")
        }
    }

    private func showProgress() {
        let spinner = NSProgressIndicator()
        spinner.style = .spinning
        spinner.startAnimation(nil)
        let label = NSTextField(labelWithString: "Connecting to workspace…")
        let cancel = NSButton(title: "Cancel", target: self, action: #selector(cancelConnection))
        cancel.keyEquivalent = "\u{1b}"

        let content = NSStackView(views: [spinner, label, cancel])
        content.spacing = 16
        content.edgeInsets = NSEdgeInsets(top: 20, left: 24, bottom: 20, right: 24)
        let panel = NSPanel(contentRect: .zero, styleMask: [.titled], backing: .buffered, defer: false)
        panel.title = "Subtract"
        panel.contentView = content
        panel.setContentSize(content.fittingSize)
        panel.center()
        panel.makeKeyAndOrderFront(nil)
        progress = panel
    }

    @objc private func cancelConnection() {
        stopForwarder()
        progress?.close()
        progress = nil
        showKeyPrompt()
    }

    private func stopForwarder() {
        try? keepAlive?.close()
        keepAlive = nil
        if let forwarder, forwarder.isRunning { forwarder.terminate() }
        forwarder = nil
    }
}
