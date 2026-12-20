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
    let persistent: Bool
    var failed = false

    init(_ vm: VZVirtualMachine, title: String, persistent: Bool) {
        machine = vm
        self.persistent = persistent
        window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1024, height: 768),
                          styleMask: [.titled, .closable, .resizable, .miniaturizable],
                          backing: .buffered, defer: false)
        super.init()
        let view = VZVirtualMachineView()
        view.virtualMachine = vm
        if #available(macOS 14.0, *) {
            view.automaticallyReconfiguresDisplay = true
        }
        window.title = title
        window.contentView = view
        window.delegate = self
        window.isReleasedWhenClosed = false
        window.center()
        window.makeKeyAndOrderFront(nil)
        window.makeFirstResponder(view)
        vm.delegate = self
    }

    func end(_ error: Error? = nil) {
        if let error = error {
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
        if !persistent || machine.state == .stopped { return true }
        let alert = NSAlert()
        alert.messageText = "Shut down the virtual machine?"
        alert.informativeText = "Save your work and shut down from inside the virtual machine when possible. Forcing it off can lose data."
        alert.addButton(withTitle: "Cancel")
        let graceful = machine.canRequestStop
        if graceful { alert.addButton(withTitle: "Shut Down") }
        if machine.canStop { alert.addButton(withTitle: "Force Off") }
        switch alert.runModal() {
        case .alertSecondButtonReturn where graceful:
            do { try machine.requestStop() } catch { NSAlert(error: error).runModal() }
        case .alertSecondButtonReturn, .alertThirdButtonReturn:
            if machine.canStop {
                machine.stop { error in
                    if let error { NSAlert(error: error).runModal() } else { self.end() }
                }
            }
        default: break
        }
        return false
    }
    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        if windowShouldClose(window) { return .terminateNow }
        return .terminateCancel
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
    let console = Console(vm, title: consoleTitle(machineName), persistent: persistent)
    app.delegate = console
    DispatchQueue.main.async {
        app.activate(ignoringOtherApps: true)
        vm.start { result in
            if case .failure(let error) = result { console.end(error) }
        }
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
