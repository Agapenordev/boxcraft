// Built and signed separately by scripts/build-apple.sh on macOS 13+.
import AppKit
import Darwin
import Virtualization

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data((message + "\n").utf8))
    exit(1)
}

func consoleTitle(_ machineName: String?) -> String {
    guard let name = machineName?.trimmingCharacters(in: .whitespacesAndNewlines),
          !name.isEmpty, name.unicodeScalars.count <= 80,
          !name.unicodeScalars.contains(where: { $0.properties.generalCategory == .control })
    else { return "BoxCraft Live" }
    return "\(name) – BoxCraft"
}

final class Console: NSObject, NSApplicationDelegate, NSWindowDelegate, VZVirtualMachineDelegate {
    let machine: VZVirtualMachine
    let window: NSWindow
    let view = VZVirtualMachineView()
    private let manager: NSRunningApplication?
    private var observation: NSKeyValueObservation?
    private let stateLabel = NSTextField(labelWithString: "Starting…")
    private lazy var managerButton = button("Manager", #selector(showManager))
    private lazy var pauseButton = button("Pause", #selector(pauseOrResume))
    private lazy var focusButton = button("Focus Guest", #selector(focusGuest))
    private lazy var fullScreenButton = button("Full Screen", #selector(toggleFullScreen))
    private lazy var shutdownButton = button("Shut Down", #selector(shutDown))
    private lazy var powerButton = button("Power Off…", #selector(confirmPowerOff))
    private var starting = true
    private var shutdownRequested = false
    private var changingState = false
    private var ended = false
    var failed = false

    init(_ vm: VZVirtualMachine, title: String, persistent: Bool, hasISO: Bool, hasNetwork: Bool) {
        machine = vm
        let parent = NSRunningApplication(processIdentifier: getppid())
        manager = parent?.bundleIdentifier == "ai.storyteller.boxcraft"
            || parent?.executableURL?.lastPathComponent == "boxcraft" ? parent : nil
        window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1024, height: 768),
                          styleMask: [.titled, .closable, .resizable, .miniaturizable],
                          backing: .buffered, defer: false)
        super.init()
        view.virtualMachine = vm
        if #available(macOS 14.0, *) {
            view.automaticallyReconfiguresDisplay = true
        }

        managerButton.isHidden = manager == nil
        managerButton.toolTip = "Switch to the virtual machine manager without closing this guest."
        focusButton.toolTip = "Send keyboard input to the guest while its display has focus."
        shutdownButton.toolTip = "Ask the guest operating system to shut down."
        powerButton.toolTip = "Force the machine off only if it cannot shut down normally."
        stateLabel.font = .systemFont(ofSize: NSFont.systemFontSize, weight: .semibold)
        stateLabel.setContentCompressionResistancePriority(.required, for: .horizontal)
        let spacer = NSView()
        spacer.setContentHuggingPriority(.defaultLow, for: .horizontal)
        let toolbar = NSStackView(views: [
            stateLabel, spacer, managerButton, pauseButton, focusButton, fullScreenButton, shutdownButton, powerButton
        ])
        toolbar.orientation = .horizontal
        toolbar.alignment = .centerY
        toolbar.spacing = 6
        toolbar.edgeInsets = NSEdgeInsets(top: 7, left: 12, bottom: 7, right: 12)

        let storage = persistent ? (hasISO ? "Writable disk · Read-only installer ISO" : "Writable disk")
                                 : "Live preview · Read-only ISO · No writable disk"
        let footer = NSTextField(labelWithString: storage + " · " + (hasNetwork ? "NAT" : "Network off"))
        footer.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
        footer.textColor = .secondaryLabelColor
        let content = NSView()
        let topLine = NSBox()
        let bottomLine = NSBox()
        topLine.boxType = .separator
        bottomLine.boxType = .separator
        for child in [toolbar, topLine, view, bottomLine, footer] {
            child.translatesAutoresizingMaskIntoConstraints = false
            content.addSubview(child)
        }
        NSLayoutConstraint.activate([
            toolbar.topAnchor.constraint(equalTo: content.topAnchor),
            toolbar.leadingAnchor.constraint(equalTo: content.leadingAnchor),
            toolbar.trailingAnchor.constraint(equalTo: content.trailingAnchor),
            topLine.topAnchor.constraint(equalTo: toolbar.bottomAnchor),
            topLine.heightAnchor.constraint(equalToConstant: 1),
            topLine.leadingAnchor.constraint(equalTo: toolbar.leadingAnchor),
            topLine.trailingAnchor.constraint(equalTo: toolbar.trailingAnchor),
            view.topAnchor.constraint(equalTo: topLine.bottomAnchor),
            view.leadingAnchor.constraint(equalTo: content.leadingAnchor),
            view.trailingAnchor.constraint(equalTo: content.trailingAnchor),
            view.bottomAnchor.constraint(equalTo: bottomLine.topAnchor),
            bottomLine.leadingAnchor.constraint(equalTo: content.leadingAnchor),
            bottomLine.heightAnchor.constraint(equalToConstant: 1),
            bottomLine.trailingAnchor.constraint(equalTo: content.trailingAnchor),
            footer.topAnchor.constraint(equalTo: bottomLine.bottomAnchor, constant: 6),
            footer.leadingAnchor.constraint(equalTo: content.leadingAnchor, constant: 12),
            footer.trailingAnchor.constraint(lessThanOrEqualTo: content.trailingAnchor, constant: -12),
            footer.bottomAnchor.constraint(equalTo: content.bottomAnchor, constant: -6),
        ])
        window.title = title
        window.contentView = content
        window.contentMinSize = NSSize(width: max(790, toolbar.fittingSize.width + 60), height: 480)
        window.collectionBehavior.insert(.fullScreenPrimary)
        window.delegate = self
        window.isReleasedWhenClosed = false
        window.center()
        window.makeKeyAndOrderFront(nil)
        window.makeFirstResponder(view)
        vm.delegate = self
        observation = vm.observe(\.state, options: [.initial, .new]) { [weak self] _, _ in self?.refresh() }
    }

    private func button(_ title: String, _ action: Selector) -> NSButton {
        let result = NSButton(title: title, target: self, action: action)
        result.bezelStyle = .rounded
        result.controlSize = .small
        return result
    }

    private func refresh() {
        let state = machine.state
        let status: String
        switch state {
        case .running: status = shutdownRequested ? "Shutdown requested" : "Running"
        case .paused: status = "Paused"
        case .pausing: status = "Pausing…"
        case .resuming: status = "Resuming…"
        case .starting: status = "Starting…"
        case .stopping: status = "Stopping…"
        case .stopped: status = starting ? "Starting…" : "Powered off"
        case .error: status = "Error"
        default: status = "Busy…"
        }
        stateLabel.stringValue = status
        stateLabel.textColor = state == .running && !shutdownRequested ? .systemGreen : .labelColor
        pauseButton.title = state == .paused || state == .resuming ? "Resume" : "Pause"
        pauseButton.isEnabled = !changingState && !shutdownRequested && (machine.canPause || machine.canResume)
        focusButton.isEnabled = state == .running
        shutdownButton.isEnabled = !changingState && !shutdownRequested && machine.canRequestStop
        powerButton.isEnabled = !changingState && machine.canStop
    }

    func didStart(_ result: Result<Void, Error>) {
        starting = false
        refresh()
        if case .failure(let error) = result { end(error) }
    }

    @objc private func showManager() {
        guard let manager, !manager.isTerminated else { return }
        if #available(macOS 14.0, *) { NSApp.yieldActivation(to: manager) }
        manager.activate(options: [])
    }

    @objc private func focusGuest() {
        window.makeFirstResponder(view)
    }

    @objc private func toggleFullScreen() {
        window.toggleFullScreen(nil)
    }

    func windowDidEnterFullScreen(_ notification: Notification) { fullScreenButton.title = "Exit Full Screen" }
    func windowDidExitFullScreen(_ notification: Notification) { fullScreenButton.title = "Full Screen" }

    @objc private func pauseOrResume() {
        guard !changingState, !shutdownRequested, machine.canPause || machine.canResume else { return }
        let resume = machine.canResume
        changingState = true
        refresh()
        let done: (Result<Void, Error>) -> Void = { [weak self] result in
            guard let self else { return }
            self.changingState = false
            self.refresh()
            if case .failure(let error) = result { NSAlert(error: error).runModal() }
        }
        if resume { machine.resume(completionHandler: done) } else { machine.pause(completionHandler: done) }
    }

    @objc private func shutDown() {
        guard !changingState, !shutdownRequested, machine.canRequestStop else { return }
        do {
            try machine.requestStop()
            shutdownRequested = true
            refresh()
        } catch { NSAlert(error: error).runModal() }
    }

    @objc private func confirmPowerOff() { confirmShutdown(closing: false) }

    private func confirmShutdown(closing: Bool) {
        let graceful = closing && !shutdownRequested && machine.canRequestStop
        let canPowerOff = machine.canStop
        guard !changingState, window.attachedSheet == nil, graceful || canPowerOff else { return }
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = closing ? "Close this virtual machine?" : "Force this virtual machine off?"
        alert.informativeText = "Save your work and shut down from inside the guest when possible. Power Off can lose data."
        alert.addButton(withTitle: "Cancel").keyEquivalent = "\u{1b}"
        if graceful { alert.addButton(withTitle: "Shut Down") }
        if canPowerOff { alert.addButton(withTitle: "Power Off") }
        alert.beginSheetModal(for: window) { [weak self] choice in
            if choice == .alertSecondButtonReturn && graceful {
                self?.shutDown()
            } else if choice == (graceful ? .alertThirdButtonReturn : .alertSecondButtonReturn) && canPowerOff {
                self?.powerOff()
            }
        }
    }

    private func powerOff() {
        guard !changingState, machine.canStop else { return }
        changingState = true
        refresh()
        machine.stop { [weak self] error in
            guard let self else { return }
            self.changingState = false
            self.refresh()
            if let error { NSAlert(error: error).runModal() } else { self.end() }
        }
    }

    func end(_ error: Error? = nil) {
        guard !ended else { return }
        ended = true
        observation?.invalidate()
        if let error {
            failed = true
            FileHandle.standardError.write(Data((error.localizedDescription + "\n").utf8))
        }
        NSApp.stop(nil)
        // Wake the event loop even when the stop came from a VM callback.
        if let event = NSEvent.otherEvent(with: .applicationDefined, location: .zero,
            modifierFlags: [], timestamp: 0, windowNumber: 0, context: nil, subtype: 0, data1: 0, data2: 0) {
            NSApp.postEvent(event, atStart: true)
        }
    }

    func guestDidStop(_ virtualMachine: VZVirtualMachine) { end() }
    func virtualMachine(_ virtualMachine: VZVirtualMachine, didStopWithError error: Error) { end(error) }
    func windowShouldClose(_ sender: NSWindow) -> Bool {
        if machine.state == .stopped && !starting { return true }
        confirmShutdown(closing: true)
        return false
    }
    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        windowShouldClose(window) ? .terminateNow : .terminateCancel
    }
    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        window.makeKeyAndOrderFront(nil)
        return true
    }
    func windowWillClose(_ notification: Notification) { end() }
}

private func storageError(_ message: String) -> NSError {
    NSError(domain: "BoxCraftStorage", code: 1, userInfo: [NSLocalizedDescriptionKey: message])
}

private func privateFile(_ url: URL) throws -> stat {
    var info = stat()
    guard lstat(url.path, &info) == 0, info.st_mode & S_IFMT == S_IFREG,
          info.st_mode & 0o077 == 0, info.st_uid == geteuid(), info.st_nlink == 1
    else { throw storageError("Expected a private BoxCraft disk file.") }
    return info
}

private func persistentStorage(_ efi: URL, loader: VZEFIBootLoader) throws -> VZVirtioBlockDeviceConfiguration {
    let dir = efi.deletingLastPathComponent()
    var inherited = stat()
    guard efi.lastPathComponent == "apple-efi",
          UUID(uuidString: dir.lastPathComponent) != nil,
          fstat(STDIN_FILENO, &inherited) == 0
    else { throw storageError("Missing BoxCraft disk lease.") }
    let spec = try privateFile(dir.appendingPathComponent("apple-disk.json"))
    guard inherited.st_dev == spec.st_dev, inherited.st_ino == spec.st_ino,
          flock(STDIN_FILENO, LOCK_EX | LOCK_NB) == 0
    else { throw storageError("BoxCraft disk lease does not match the machine.") }
    let image = dir.appendingPathComponent("disk.raw")
    _ = try privateFile(image)
    if !FileManager.default.fileExists(atPath: efi.path) {
        // No overwrite, even if a stale file or dangling link occupies the final name.
        let temp = dir.appendingPathComponent("efi-" + UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: temp) }
        _ = try VZEFIVariableStore(creatingVariableStoreAt: temp, options: [])
        guard chmod(temp.path, 0o600) == 0, link(temp.path, efi.path) == 0 else {
            throw storageError("Cannot publish the Apple EFI variable store.")
        }
    }
    _ = try privateFile(efi)
    loader.variableStore = VZEFIVariableStore(url: efi)
    let attachment = try VZDiskImageStorageDeviceAttachment(url: image, readOnly: false)
    return VZVirtioBlockDeviceConfiguration(attachment: attachment)
}

private func networkDevice(_ efi: URL) throws -> VZVirtioNetworkDeviceConfiguration {
    let text = efi.deletingLastPathComponent().lastPathComponent.replacingOccurrences(of: "-", with: "")
    let address = "02:" + stride(from: 0, to: 10, by: 2).map { offset in
        let start = text.index(text.startIndex, offsetBy: offset)
        return String(text[start..<text.index(start, offsetBy: 2)])
    }.joined(separator: ":")
    guard let mac = VZMACAddress(string: address) else { throw storageError("Invalid Apple VM network identity.") }
    let adapter = VZVirtioNetworkDeviceConfiguration()
    adapter.macAddress = mac
    adapter.attachment = VZNATNetworkDeviceAttachment()
    return adapter
}

func run(_ action: String, machineName: String?) throws -> Bool {
    guard VZVirtualMachine.isSupported else { fail("Virtualization is unavailable on this Mac.") }
    if action == "probe" { return true }
    let persistent = action == "disk"
    let env = ProcessInfo.processInfo.environment
    let dir = FileManager.default.temporaryDirectory.appendingPathComponent("BoxCraft-" + UUID().uuidString)
    if !persistent { try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: false) }
    defer { if !persistent { try? FileManager.default.removeItem(at: dir) } }
    let config = VZVirtualMachineConfiguration()
    config.cpuCount = 1
    config.memorySize = 1024 * 1024 * 1024
    let loader = VZEFIBootLoader()
    if !persistent {
        loader.variableStore = try VZEFIVariableStore(creatingVariableStoreAt: dir.appendingPathComponent("efi"), options: [])
    }
    config.bootLoader = loader
    config.platform = VZGenericPlatformConfiguration()
    if action == "check" {
        try config.validate()
        _ = VZVirtualMachine(configuration: config)
        return true
    }
    let media = env["BOXCRAFT_ISO"]
    guard persistent || (action == "live" && media != nil),
          let cpus = Int(env["BOXCRAFT_CPUS"] ?? ""), let mib = UInt64(env["BOXCRAFT_MIB"] ?? ""),
          mib <= 16777216, env["BOXCRAFT_FIRMWARE"] == "UEFI" else { fail("Invalid VM configuration.") }
    config.cpuCount = cpus
    config.memorySize = mib * 1024 * 1024
    if let media {
        let iso = try VZDiskImageStorageDeviceAttachment(url: URL(fileURLWithPath: media), readOnly: true)
        config.storageDevices.append(VZUSBMassStorageDeviceConfiguration(attachment: iso))
    }
    if persistent {
        guard let path = env["BOXCRAFT_EFI"] else { fail("Missing Apple EFI storage.") }
        let efi = URL(fileURLWithPath: path)
        config.storageDevices.append(try persistentStorage(efi, loader: loader))
        if env["BOXCRAFT_NAT"] == "1" { config.networkDevices = [try networkDevice(efi)] }
    }
    let gpu = VZVirtioGraphicsDeviceConfiguration()
    gpu.scanouts = [VZVirtioGraphicsScanoutConfiguration(widthInPixels: 1024, heightInPixels: 768)]
    config.graphicsDevices = [gpu]
    config.keyboards = [VZUSBKeyboardConfiguration()]
    config.pointingDevices = [VZUSBScreenCoordinatePointingDeviceConfiguration()]
    config.entropyDevices = [VZVirtioEntropyDeviceConfiguration()]
    try config.validate()
    let app = NSApplication.shared
    app.setActivationPolicy(.regular)
    let vm = VZVirtualMachine(configuration: config)
    let console = Console(vm, title: consoleTitle(machineName), persistent: persistent,
                          hasISO: media != nil, hasNetwork: !config.networkDevices.isEmpty)
    app.delegate = console
    DispatchQueue.main.async {
        app.activate(ignoringOtherApps: true)
        vm.start(completionHandler: console.didStart)
    }
    app.run()
    return !console.failed
}

do {
    let arguments = CommandLine.arguments.dropFirst()
    guard let action = arguments.first,
          arguments.count == 1 || (["live", "disk"].contains(action) && arguments.count == 2)
    else { fail("Expected probe, check, live or disk [machine name].") }
    exit(try run(action, machineName: arguments.dropFirst().first) ? 0 : 1)
} catch { fail(error.localizedDescription) }
