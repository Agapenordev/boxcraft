# BoxCraft product specification

**One library for the virtual machines on your computer.** BoxCraft is an experimental Rust desktop alternative to Oracle VirtualBox. Use the virtualization your computer already has. Keep the controls, diagnostics and files understandable when you switch hosts.

A possible launch line once the boot path ships across hosts is **“Your machine already knows how to virtualize. Give it a better window.”** For now describe exactly which host and guest combinations work. BoxCraft is independent of Oracle and Broadcom.

## The experiment

Can one Craft desktop application make a disposable OS test as easy as choosing an ISO, while keeping the controls needed for a multi-machine development lab? The first proof is to define a machine, verify the native accelerator, start disposable installation media and get back to the same library after closing the console. No account, network connection, imported driver or privileged GUI should be required to use the library.

VirtualBox sets the interaction baseline. A left-hand inventory controls a detail view, settings are grouped by hardware, and a selected machine leads to its console, snapshots and logs. VMware Workstation Pro sets the breadth of scope. **All Workstation Pro capabilities are in scope**, including less visible CLI, remote, device, developer, administration and older workflows. Each documented behavior inherits scope even before it has a separate row. Use [the feature matrix](FEATURES.md) for the testable work breakdown and [the roadmap](../ROADMAP.md) for sequencing.

### Who it serves

| Person | Task | Success |
| --- | --- | --- |
| First-time user | Try a Linux distribution from a downloaded ISO | The user knows what will run, which resources it will use and what survives closing it. |
| Developer | Keep Windows and Linux environments side by side | Create once, start from the GUI or CLI, snapshot before changes and restore a known state. |
| Lab owner | Model a client, router and server on two isolated networks | Share a reproducible topology, start in order, observe traffic and roll back together. |
| Administrator | Move an appliance between a laptop and a managed host | See hardware, policy and format incompatibilities before transferring data. Verify the copy and retain the source. |

## Workflows and acceptance

1. **First run.** With no library, show an empty inventory with entry points for creation and the ISO catalog. Report the host OS, architecture and the actual backend state. A user without KVM access can still manage definitions. The explicit host check creates and releases a disposable empty VM where supported. It never boots a guest.
2. **[Guided setup](GUIDED-SETUP.md).** Choose an ISO and review the suggested OS and resources, or start without media. Enter a name, guest OS label, CPU count, RAM in MiB, proposed disk size in GiB and network mode. Default to an unplugged adapter. Reject invalid names, duplicate names and invalid sizes before writing. A definition costs no disk capacity beyond its metadata. Display pending settings as intent until a backend realizes them.
3. **Work across interfaces.** Create in the desktop, list in the CLI, change CPU count by UUID, reload the desktop and see the change. A simultaneous edit must return a conflict. The old selection and the unsaved form stay available after a failed write. Removing a definition requires confirmation in the desktop and never deletes media.
4. **Try a live ISO.** Choose a trusted ISO locally or from the [catalog](CATALOG.md). On Linux x86-64, start a BIOS or UEFI guest with KVM, the selected CPU and memory, a read-only optical drive, no writable disks and no network. Show these differences from the definition before launch. A missing accelerator or runtime must give an actionable error. Returning to the manager keeps the guest alive. Confirming power-off discards the session. Disk installation, host shares and background supervision are later milestones.
5. **Inspect an appliance.** For OVF and descriptor-first OVA, report system names and disk and network counts without dereferencing files, writing anything or trusting credentials. For full import, build a reviewable plan of conversions, required devices and warnings. Refuse partial execution if required hardware or integrity checks fail.
6. **Install and recover.** In the persistent release, choose a host location, see capacity and preallocation costs, attach media, install, eject and boot the disk. Save a snapshot, modify a guest marker, restore and verify the marker. Distinguish a guest shutdown request from forced power loss and a saved RAM image from a disk snapshot.
7. **Migrate.** A user can inspect a foreign machine on a host with no matching accelerator. Surface unsupported architecture, encryption, firmware, controllers, saved state and network mappings before making copies. Keep originals unchanged, assign new identities for copies and retain identities for moves.

## Interaction contract

- **Manager.** Search by name or OS. Keep a single visible selection, a clear empty state and separate host diagnostics. Refresh is explicit. Disable conflicting actions during edits. Distinguish local definitions, active sessions and remote machines.
- **Settings.** Stable sections for general, system, display, storage, audio, networking, ports, guest integration and protection. Start with sensible defaults. Explain which changes need a restart. Validate cross-field constraints before creating host objects.
- **Console.** Use an [embedded Linux display](CONSOLE.md) with visible input ownership, release instructions, pause, full screen and power controls. Other providers use [native windows](HOSTS.md). Later support tabs, detached views and seamless guest windows. Never silently enable clipboard, microphone, USB, host folders or networking.
- **Tools.** Media and network managers, snapshots, recording, activity, jobs, logs, appliance exchange, remote hosts and preferences are reusable views of the same engine. Show progress, cancellation boundaries, affected files and retry or recovery options.
- **Access.** Keyboard navigation and visible focus, screen-reader labels and state, text plus icons for status, scalable type, localization, high contrast and reduced motion are acceptance criteria for release. Use suite appearance and vocabulary. Do not copy vendor UI assets, text or brand marks.

## What counts as parity

A developer can repeat each matrix test with an owned or redistributable fixture on a recorded host, backend, guest, architecture and version. A feature needs a successful round trip, a failure case with recovery, an accessible GUI where relevant and headless coverage for operations that do not inherently require a window. Record platform gaps at the feature level. A limitation of one platform does not remove a requirement. Never report guest support from a configuration field, a device node or a successful empty VM check.

The experiment uses clean-room behavior specifications, published file and protocol documentation, native APIs and separately installed host tools. Reproduce the useful workflow, including extension-dependent and historical capabilities. Vendor binaries, license checks, private services and guest tools are not redistributed. Describe external requirements accurately and choose independent implementations or authorized integrations.

## Open decisions before the persistent release

- Compare a managed libvirt connection and a directly supervised QEMU process on lifecycle recovery, install friction, console integration and permission scope. Measure before standardizing the Linux provider.
- Test Hyper-V managed VMs and Windows Hypervisor Platform separately, including Windows editions and VBS configurations. Decide which handles the standard Windows workflow.
- Prototype Linux on Apple silicon using Virtualization.framework. Measure feature gaps before funding a lower-level Hypervisor.framework device model.
- Choose the first durable disk and firmware combinations after testing crash recovery, conversion and license provenance. Preserve the capability to read existing libraries across upgrades.
