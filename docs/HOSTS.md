# Live boot and host testing

Live media opens without a persistent guest disk or a configured network adapter. The selected firmware and architecture are saved on the definition. **Auto** defaults to BIOS on Linux and UEFI for native 64-bit guests on Windows and macOS. The 32-bit x86 profile selects BIOS. Pick native images for the target architecture. There is no cross-architecture CPU emulation in this build.

| Host | Provider and display | Status |
| --- | --- | --- |
| Linux x86-64 | KVM with QEMU. The desktop has an [embedded console](CONSOLE.md). CLI live opens GTK. | Booted FreeDOS 1.4 through legacy BIOS, Alpine x86 through BIOS and Debian 13.8 through both BIOS and UEFI. |
| Linux Arm64 | KVM | Probe only, live boot pending. |
| Windows x64 | Hyper-V with VMConnect. Generation 1 for BIOS and Generation 2 for UEFI. | Rust host code cross-checked. Windows execution, cleanup and console handoff pending. |
| macOS 13+ | Apple Virtualization.framework with VZVirtualMachineView. EFI, native architecture only. | Rust host code cross-checked. Swift build, signing and guest tests pending on Mac. |

## Linux

Install QEMU with x86 system emulation, VGA, VNC and KVM support. The CLI also needs GTK. Use SeaBIOS for ordinary or legacy boot. For UEFI install the distribution's OVMF package. Detection checks the Fedora stateless firmware and raw code/variable pairs in /usr/share/OVMF. BoxCraft uses a temporary overlay for writable variables. 32-bit UEFI, Secure Boot, floppy images, suspend and TPM are pending. Booting a 16-bit DOS payload uses a legacy PC profile, not a 16-bit host.

The FreeDOS 1.4 LiveCD uses a fallback RAM-disk driver on QEMU. Its startup script warns that some packages are unavailable even with 1 GiB RAM. The default 512 MiB preset reaches a working shell with the CD mounted. Use the live environment option. BoxCraft has no installation disk in this mode.

Run `boxcraft-cli devices` or choose **USB & GPU** in the selected machine. Physical devices are opt-in for a single boot. The desktop rechecks the selected identifiers at launch. The CLI accepts one `--usb` and one `--gpu` argument with identifiers from that command. USB uses the Linux bus, address, vendor and product. Host input, hub and storage interfaces are excluded. A display adapter must be a spare, non-boot VGA device previously assigned to vfio-pci in its own IOMMU group. No host driver, permissions, binding, group or boot settings are changed. The guest retains its emulated VGA. A passed-through GPU may output on a physical monitor. Hardware assignment and release remain unverified. See [QEMU USB](https://www.qemu.org/docs/master/system/devices/usb.html) and the [Linux VFIO group model](https://www.kernel.org/doc/html/latest/driver-api/vfio.html).

## Windows handoff test

Use an existing Hyper-V installation with management tools, Windows PowerShell, VMConnect and an account allowed to manage local Hyper-V VMs. No auto-elevation. The [PowerShell adapter](../crates/host/native/hyper-v.ps1) uses an invocation-specific name and the object returned by [New-VM](https://learn.microsoft.com/en-us/powershell/module/hyper-v/new-vm). It removes network adapters and automatic checkpoints. UEFI live boot disables Secure Boot only for this temporary VM. Media must be readable by the Hyper-V service. Closing VMConnect ends the temporary run. Cleanup uses the original VM ID in a finally block. An abrupt host or PowerShell termination may leave an entry. Inspect its ID and storage before manual cleanup.

1. Record existing VM IDs. Build the workspace and run the CLI host and check commands. The diagnostic creates and removes a diskless Gen 2 VM without starting it.
2. Try a local x64 EFI ISO and a BIOS-compatible x86 Linux ISO. Verify [generation limits](https://learn.microsoft.com/en-us/windows-server/virtualization/hyper-v/plan/should-i-create-a-generation-1-or-2-virtual-machine-in-hyper-v), startup, media access and the absence of a connected NIC. Legacy OS support depends on the guest and virtual hardware.
3. Test inaccessible media, a non-admin account, closing VMConnect and guest shutdown. Confirm the initial set of VM IDs remains. Save errors without host names or guest paths.

## macOS handoff test

Run `cargo build --workspace --locked` and `scripts/build-apple.sh` with Xcode command line tools. For a release build use `scripts/build-apple.sh release`. The Rust adapter looks for the helper beside the executable. The script signs that helper locally with the virtualization entitlement. Distribution signing and notarization are separate work.

Run host and check before starting a native Linux EFI ISO. The [Swift helper](../crates/host/native/main.swift) uses [Apple's Linux VM model](https://developer.apple.com/documentation/virtualization/running-gui-linux-in-a-virtual-machine-on-a-mac), read-only USB mass storage, temporary EFI variables, Virtio graphics and virtual input. Verify unsupported hosts, wrong architecture, CPU/memory limits, focus, shutdown, closing the window and removal of temporary storage. x86 BIOS on Apple silicon requires a different provider.
