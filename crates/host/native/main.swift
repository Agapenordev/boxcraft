// Built and signed separately by scripts/build-apple.sh on macOS 13+.
import AppKit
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

final class Console: NSObject, NSWindowDelegate, VZVirtualMachineDelegate {
    let machine: VZVirtualMachine
    let window: NSWindow
    var failed = false

    init(_ vm: VZVirtualMachine, title: String) {
        machine = vm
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
    func windowWillClose(_ notification: Notification) { end() }
}

func run(_ action: String, machineName: String?) throws -> Bool {
    guard VZVirtualMachine.isSupported else { fail("Virtualization is unavailable on this Mac.") }
    if action == "probe" { return true }
    let env = ProcessInfo.processInfo.environment
    let dir = FileManager.default.temporaryDirectory.appendingPathComponent("BoxCraft-" + UUID().uuidString)
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: false)
    defer { try? FileManager.default.removeItem(at: dir) }
    let config = VZVirtualMachineConfiguration()
    config.cpuCount = 1
    config.memorySize = 1024 * 1024 * 1024
    let loader = VZEFIBootLoader()
    loader.variableStore = try VZEFIVariableStore(creatingVariableStoreAt: dir.appendingPathComponent("efi"), options: [])
    config.bootLoader = loader
    config.platform = VZGenericPlatformConfiguration()
    if action == "check" {
        try config.validate()
        _ = VZVirtualMachine(configuration: config)
        return true
    }
    guard action == "live", let path = env["BOXCRAFT_ISO"],
          let cpus = Int(env["BOXCRAFT_CPUS"] ?? ""), let mib = UInt64(env["BOXCRAFT_MIB"] ?? ""),
          mib <= 16777216, env["BOXCRAFT_FIRMWARE"] == "UEFI" else { fail("Invalid live configuration.") }
    config.cpuCount = cpus
    config.memorySize = mib * 1024 * 1024
    let iso = try VZDiskImageStorageDeviceAttachment(url: URL(fileURLWithPath: path), readOnly: true)
    config.storageDevices = [VZUSBMassStorageDeviceConfiguration(attachment: iso)]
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
    let console = Console(vm, title: consoleTitle(machineName))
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
          arguments.count == 1 || (action == "live" && arguments.count == 2)
    else { fail("Expected probe, check or live [machine name].") }
    exit(try run(action, machineName: arguments.dropFirst().first) ? 0 : 1)
} catch { fail(error.localizedDescription) }
