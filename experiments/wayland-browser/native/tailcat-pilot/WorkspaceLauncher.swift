import AppKit

@main
@MainActor
final class WorkspaceLauncher: NSObject {
    private struct ForwarderRequest: Encodable {
        let activation: String
        let devicePrivateKey: String

        enum CodingKeys: String, CodingKey {
            case activation
            case devicePrivateKey = "device_private_key"
        }
    }

    private enum DeviceError: Error {
        case generationFailed
    }

    private let forwarderURL = Bundle.main.bundleURL.appendingPathComponent("Contents/MacOS/workspace-forwarder")
    private var device: WorkspaceDevice?
    private var forwarder: Process?
    private var keepAlive: FileHandle?
    private var progress: NSPanel?
    private static var launcher: WorkspaceLauncher?

    #if SUBTRACT_POC_CLIENT
    private static let activationInstructions = "Copy your device code into the Subtract dashboard."
    private static let activationSource = "the Subtract dashboard"
    #else
    private static let activationInstructions = "Send your device code to your workspace admin to get an activation code."
    private static let activationSource = "your workspace admin"
    #endif

    static func main() {
        let launcher = WorkspaceLauncher()
        Self.launcher = launcher
        let status = subtract_workspace_run {
            // Let winit finish launching AppKit before presenting a modal pairing dialog.
            DispatchQueue.main.async { WorkspaceLauncher.launcher?.beginPairing() }
        }
        launcher.stopForwarder()
        Self.launcher = nil
        if status != 0 { exit(status) }
    }

    private func beginPairing() {
        installEditMenu()
        do {
            device = try WorkspaceKey.device(create: generateDevice)
            if !NSEvent.modifierFlags.contains(.option),
               let activation = try WorkspaceKey.loadActivation(), Self.isActivation(activation) {
                connect(activation, remember: false)
            } else {
                showActivationPrompt()
            }
        } catch {
            let alert = NSAlert()
            alert.messageText = "Subtract couldn’t load your device key"
            alert.informativeText = "Unlock your login Keychain, then reopen Subtract."
            alert.addButton(withTitle: "Quit")
            alert.runModal()
            NSApp.terminate(nil)
        }
    }

    private func generateDevice() throws -> WorkspaceDevice {
        let process = Process()
        let output = Pipe()
        process.executableURL = forwarderURL
        process.arguments = ["--generate-device"]
        process.standardOutput = output
        process.standardError = FileHandle.nullDevice
        try process.run()
        let data = output.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        guard process.terminationStatus == 0 else { throw DeviceError.generationFailed }
        return try JSONDecoder().decode(WorkspaceDevice.self, from: data)
    }

    private func installEditMenu() {
        let edit = NSMenu(title: "Edit")
        edit.addItem(withTitle: "Paste", action: #selector(NSText.paste(_:)), keyEquivalent: "v")
        edit.addItem(withTitle: "Select All", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a")
        let item = NSMenuItem()
        item.submenu = edit
        NSApp.mainMenu?.addItem(item)
    }

    private func showActivationPrompt(detail: String? = nil) {
        guard let device else { return }
        var message = detail ?? Self.activationInstructions
        var activation = ""
        while true {
            let alert = NSAlert()
            let field = NSSecureTextField()
            field.stringValue = activation
            field.widthAnchor.constraint(equalToConstant: 325).isActive = true
            field.setAccessibilityLabel("Activation code")
            let content = NSStackView(views: [NSTextField(labelWithString: "Activation code"), field])
            content.orientation = .vertical
            content.alignment = .leading
            content.spacing = 4
            content.setFrameSize(content.fittingSize)
            alert.messageText = "Connect to your workspace"
            alert.informativeText = message
            alert.accessoryView = content
            alert.addButton(withTitle: "Connect")
            alert.addButton(withTitle: "Copy Device Code")
            alert.addButton(withTitle: "Quit")
            alert.window.initialFirstResponder = field
            let response = alert.runModal()
            activation = field.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
            switch response {
            case .alertFirstButtonReturn:
                if Self.isActivation(activation) {
                    connect(activation, remember: true)
                    return
                }
                message = "Enter the activation code from \(Self.activationSource)."
            case .alertSecondButtonReturn:
                let pasteboard = NSPasteboard.general
                pasteboard.clearContents()
                if pasteboard.setString(device.publicKey, forType: .string) {
                    message = "Device code copied. \(Self.activationInstructions)"
                } else {
                    message = "Subtract couldn’t copy your device code."
                }
            default:
                NSApp.terminate(nil)
                return
            }
        }
    }

    private func connect(_ activation: String, remember: Bool) {
        guard let device else { return }
        let child = Process()
        let input = Pipe()
        let output = Pipe()
        child.executableURL = forwarderURL
        child.standardInput = input
        child.standardOutput = output
        child.standardError = ProcessInfo.processInfo.environment["SUBTRACT_LATENCY_TRACE"] == "1"
            ? FileHandle.standardError : FileHandle.nullDevice
        do {
            var payload = try JSONEncoder().encode(
                ForwarderRequest(activation: activation, devicePrivateKey: device.privateKey)
            )
            payload.append(10)
            try child.run()
            forwarder = child
            keepAlive = input.fileHandleForWriting
            try keepAlive?.write(contentsOf: payload)
        } catch {
            stopForwarder()
            DispatchQueue.main.async { self.showActivationPrompt(detail: "Subtract couldn’t start the connection.") }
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
                self.finishConnection(response, activation: activation, remember: remember)
            }
        }
    }

    private static func isActivation(_ activation: String) -> Bool {
        guard activation.hasPrefix("swp2_"), (6...4101).contains(activation.utf8.count) else { return false }
        return activation.utf8.dropFirst(5).allSatisfy {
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

    private func finishConnection(_ response: String, activation: String, remember: Bool) {
        guard let port = UInt16(response), port > 0 else {
            stopForwarder()
            let detail: String
            switch response {
            case "invalid-key":
                detail = "This activation code is invalid."
            case "wrong-device":
                detail = "This activation code belongs to a different device. \(Self.activationInstructions)"
            default:
                detail = "Subtract couldn’t reach your workspace."
            }
            showActivationPrompt(detail: detail)
            return
        }
        if remember && !WorkspaceKey.saveActivation(activation) {
            let alert = NSAlert()
            alert.messageText = "Activation couldn’t be saved"
            alert.informativeText = "Enter your activation code again the next time you open Subtract."
            alert.addButton(withTitle: "Continue")
            alert.runModal()
        }

        subtract_workspace_connected(port)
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
        showActivationPrompt()
    }

    private func stopForwarder() {
        try? keepAlive?.close()
        keepAlive = nil
        if let forwarder, forwarder.isRunning { forwarder.terminate() }
        forwarder = nil
    }
}
