# Desktop reference audit

**2026-12-19 · Linux x86-64.** The goal is to learn which decisions a VM owner makes and when. BoxCraft uses Craft navigation, typography, spacing, icons and controls. Screenshots, assets and binaries from the two reference applications stay outside the repository. The [published screenshots](../README.md) show BoxCraft and its own guest sessions.

## Inspection conditions

- **Observed** means a window, menu or accessibility tree was inspected in a running app. **Exercised** means an operation was also performed on disposable data. A visible action is not proof of its effect. **Documented** means the workflow comes from the cited guide. **Pending** identifies untested cases.
- Used the [official VirtualBox 7.2.24 build 175303](https://download.virtualbox.org/virtualbox/7.2.24/) for Debian 13 amd64, checked against the published SHA-256. Ran the manager in a disposable rootless container with an isolated display, temporary home, no network, no host virtualization devices and no host account data. Inspected the windows and Qt accessibility tree. The manager worked without host driver installation. The unprivileged container could not start its own VM.
- For the console, booted an isolated Debian 13 VM under QEMU/KVM with nested virtualization, six vCPUs, 5 GiB of RAM and no network. Installed the same package and loaded the VirtualBox modules inside that disposable VM only. Ran the GUI as an ordinary test account under Xvfb. The inner VirtualBox guest used 256 MiB, a virtual IDE CD drive, no network and the [BoxCraft test sector](../scripts/boot-test.S).
- Other reference data consisted of a synthetic powered-off Linux VM, an empty sparse drive, a snapshot, an exported OVF 2.0 appliance and a checksum-verified [Debian netinst](https://cdimage.debian.org/debian-cd/current/amd64/iso-cd/) 13.8.0 image. No user VMs, cloud profiles, USB devices or license keys were involved.
- **VMware Workstation Pro 26H2** ran in a separate Debian 13 guest with 8 vCPUs and 12 GiB RAM under nested KVM, using the supplied Linux installer after explicit license acceptance. The outer VM had no network adapter. No personal inventory was imported. The new findings below supplement the [archived vendor guide](https://internet-lab.ru/sites/internet-lab.ru/files/2024-09/workstation-pro-17-user-guide.pdf) and [release changes](FEATURES.md).

## VirtualBox manager

| Area | Evidence and behavior | BoxCraft decision |
| --- | --- | --- |
| First launch | Observed a choice of simple or expert interaction and setup, create, open and import entry points. A nonfatal USB warning appeared independently. | Let the user start immediately. Keep host diagnostics separate from the creation form. Reveal advanced fields in context. |
| Navigation | Visited all seven global areas. The initial view offers fewer controls. The selected tool changes the available commands. | Use a Craft shell with a library column, a context toolbar and a keyboard-accessible workspace. Give global operations a route independent of the selected guest. |
| New machine | Exercised the short flow, including default OS choice from the name, resource limits, firmware, review and creation. In advanced mode observed four expandable sections with localized validation. | Provide one editable model and a brief summary with **Customize hardware**. Keep an alternative to automated setup on the same path. |
| Installer detection | Selected Debian 13.8 media. The UI detected Debian 13 x64 and offered automation. Incomplete account details blocked finishing. Background install, hostname, domain, tools media and a conditional product key were present. | Show evidence and editable suggestions immediately. Gate actual unattended installation on a tested recipe. Keep credentials out of definitions. |
| Disk creation | Observed new, reuse and no-disk choices, location, allocation and format-dependent splitting. | Explain persistent versus temporary storage early. Separate logical size from allocated bytes. Require explicit intent for existing disks. |
| Selected machine | Observed ordered configuration summaries, preview, power state, groups, search and foreground, headless and detachable launches. | Keep name, state, capabilities and primary action together. Use concrete labels for planned settings and live boot effects. |
| Machine settings | Switched simple and expert modes, inspected the searchable settings tree and opened network mapping. Expert mode exposed advanced categories and controls. | Use a Craft inspector with categories, search and error links to related fields. Persist preferred detail level. |
| Snapshots | Created a powered-off snapshot. Observed current-state marker, properties and separate restore and delete actions. | Use a tree, visible current state and recovery preview. Show affected descendants and estimated merge cost. |
| Clone | Observed current or complete history, linked or independent storage, MAC handling, disk names and identity preservation. | Present independence and parent dependence in plain language with a copy-versus-move identity policy. |
| Logs, activity, files | Visited all three VM views. Logs had search, filter, bookmarks, refresh and export. Activity separated CPU, RAM, disk and network. File transfer exposed two roots and a session requirement. | Reuse Craft lists, search and meters. Show prerequisites and no-data states. Require a scoped guest session for transfers. |
| Global preferences | Inspected the general, input, update, language, display and proxy categories, including separate manager and guest shortcuts. | Use suite preferences and keymaps. Keep host capture and release shortcuts visible during keyboard remapping. |
| Media | Observed disk, optical and floppy inventories, allocation sizes and attachment-sensitive actions. Opened the disk creator. | Build one indexed media browser with consumers, locations, backing chains and a safe detach path. |
| Networks | Observed host-only, NAT and cloud inventories plus adapter forwarding rules with protocol, two addresses and two ports. | Put shared networks in a global editor. A machine references a network and owns adapter-specific settings. |
| Import and export | Visited both dialogs. Exported a disposable VM via VBoxManage and opened the result for import review. Observed device inclusion, naming, location, address reuse, manifest and disk conversion options. | Start with **Inspect appliance** before any conversion. Make every remap and unsupported device explicit on import. |
| Extensions, cloud and resources | Visited extension management, cloud profiles and host resources. No external services were connected. | Require explicit connection and trust before enabling remote or privileged operations. Keep local use independent. |

### Settings inventory

The advanced machine-settings tree exposed ten categories. The table records controls observed through the UI and accessibility tree. Individual hardware effects were not exercised.

| Area | Specific cases to cover |
| --- | --- |
| General | Identity, guest family and release, snapshot location, clipboard, drag/drop, notes, disk encryption |
| System | Memory, boot order, chipset, TPM, pointer, APIC, clock, firmware, secure boot, keys, CPU count, cap, PAE, nested virtualization, paravirtualization and paging |
| Display | Graphics controller, VRAM, monitor count, scaling, 3D, remote access, authentication and per-screen recording quality, frame rate and file size |
| Storage | Controller tree, ports, cache, optical and floppy media, passthrough, solid-state and hotplug flags, size, path and attachment information |
| Audio | Backend, controller, microphone and playback controls |
| Network | Adapter tabs, attachment mode, model, MAC, visibility, cable state, custom properties and forwarding |
| Serial | Per-port enablement, addresses, IRQ, host mode, socket and pipe endpoints |
| USB | Controller generation and ordered device filters |
| Shared folders | Machine-specific shares, add, edit and remove |
| Console appearance | Menu availability, toolbar location and status indicators |

## VirtualBox console

The test CD reached its banner. We inspected all six top-level menus, exercised pause and the close dialog, cancelled once, then saved machine state and confirmed the saved state via VBoxManage. Starting it again produced a restore event and a transition to running in the VM log. We then powered it off. This exercise covers control flow and saved-state handling. It does not validate guest additions, data persistence or a clean OS shutdown.

| Surface | Observed in the running app | BoxCraft decision |
| --- | --- | --- |
| Frame and notifications | The title reflected pause. The status bar showed device icons and the host key. A notification drawer overlapped the framebuffer. | Show capture state, release shortcut, power state and attachments in a Craft status bar. Put diagnostics where they do not cover guest prompts. |
| File and close | Preferences, warning reset and close. The close dialog offered save state, shutdown signal and power off. Save was selected and shutdown was unavailable while paused. | Separate disconnect, save, graceful shutdown and forced stop. Name the data that will be lost. Default to the safest supported operation. |
| Machine | Settings, snapshot, session, files, logs and power actions. Session tabs covered configuration, runtime and activity. Runtime reported the execution engine, paging, guest tools, display and transfer modes. | Put observed values next to requested settings. Mark missing data and unavailable actions explicitly. |
| View | Fullscreen, seamless, scaling, sizing, screenshot, recording, menu and status bar controls and per-screen resolution. Some modes were disabled while paused. | Preserve layout per monitor. Keep a discoverable exit path from every mode. |
| Input | Keyboard preferences, soft keyboard, named special sequences and mouse integration. Key injection was unavailable while paused. | Show the host shortcut alongside guest actions. Never queue accidental input for resume. |
| Devices | Optical media, sound, folders, clipboard, drag/drop and guest tools. Clipboard direction and clipboard file transfer had separate controls. | Distinguish each direction and payload permission. Surface only present devices, with a route to configure others. |
| Help | Local help, documentation, project, issue and community links and version information. | Provide offline shortcut help, version and capability information and explicit external link actions. |

**Regression case for RUN03 and RUN04.** Opening the close dialog on the paused guest produced an invalid-state notification while VirtualBox queried ACPI readiness. For BoxCraft, open the close dialog on a paused guest without probing a running-only API. Cancel must leave the guest paused. Saving must be reversible by resume. A forced stop requires a separate confirmation.

## Workstation Pro 26H2 hands-on comparison

**Tested on 2026-12-19.** The Linux installer reported 26.5.0 build 25993741. A small desktop ran via Xvfb and Openbox under a normal test account. We used the GTK accessibility tree, screenshots and input automation, plus vendor CLI output and VM logs. The kernel modules were installed in the disposable guest. No host device or external service was connected. See [console interaction notes](CONSOLE.md) for power, capture, navigation and failure behavior.

| Surface | Observed or exercised | Design consequence |
| --- | --- | --- |
| Home and library | Opened the home tab, machine summaries, guest tabs and a running display. Home supports creation, opening, remote connections and help. The inventory included search, favorites and state indicators. VM details included device summaries, description, creation time, compatibility and configuration location. | Preserve a familiar left inventory, a selection-aware toolbar and a grouped detail view. Keep the path back to the running guest visible. |
| Main menus | Inspected File, Edit, View, VM, Tabs and Help. File included scanning, remote connections, OVF export and disk mounting. Edit housed global preferences and network editing. Commands varied by power state. | Preserve global versus per-machine scope. Avoid menu actions that merely imply future support. |
| Typical creation | Step through local drive, ISO or deferred setup, name and location, disk size and final review. Created a Debian VM with auto-start unchecked. An inaccessible drive showed a recoverable warning. | Let a user review defaults and create without starting. Distinguish source errors from unavailable automation. |
| Custom creation | Reached final review on the deferred branch. Compatibility showed supported products and limits. Visited guest selection, name, processors, RAM, network mode, SCSI controller, IDE/SCSI/SATA/NVMe disk type, new/existing/physical disk, capacity and filenames. Cancelled without writing. | Preserve the same draft between quick and custom setup. Explain the effects of compatibility choices and split versus preallocated disks. |
| Hardware | Visited all eight hardware rows on the Debian fixture. Memory showed guest minimum, recommendation and host headroom. Other rows covered sockets and cores, disk capacity, CD/DVD, NAT, sound, USB compatibility and monitor/3D settings. | Show suggested values, observed host constraints and chosen values separately. Expose actual GPU passthrough independently of accelerated virtual display. |
| Options | Visited identity, power, shared folders, snapshots, AutoProtect, guest isolation, encryption, guest tools, VNC, metadata, autologin and advanced debugging. Autologin was unavailable on the fixture. | Give a reason for each unavailable action. Never turn a guest preference into implicit host permissions. |
| Preferences | Stepped through all eight categories. Workspace included tab restoration, close behavior, shared-folder defaults, startup intervals, screenshots and saved logins. Other categories covered capture, hotkeys, autofit, updates, feedback, memory reservation and background snapshot priorities. | Keep global preferences distinct from VM settings. Make the capture chord discoverable in the console itself. |
| Snapshots and clone | Took a named powered-off snapshot, confirmed the name and count via vmrun, opened the manager with current-state, zoom, description, retention and AutoProtect controls. Opened clone wizard, inspected current state versus existing snapshot, linked versus full clone. Cancelled. | Clearly label backing dependencies and power-state constraints before the copy starts. |
| Network editor | Inspected bridged, host-only and NAT rows, mapping, DHCP, host adapter, subnet and MTU controls, then opened NAT settings with gateway, IPv6, forwarding, UDP timeout and advanced protocol options. No edits applied. | Give each VM a network reference with a link to global configuration. Preview forwarding visibility and affected guests. |
| Remote and command line | Opened the server login, left credentials blank, cancelled. Read vmcli module help and vmrest options. Exercised vmrun list, snapshot listing, pause, unpause and hard stop. | Track separate credential scope and operation state. Scheduled and API workflows must have the same recoverable errors. |

### Installer comparison

All media were renamed locally to avoid relying on a full release filename. The two Ubuntu images came from the [same 24.04 release series](https://releases.ubuntu.com/24.04/SHA256SUMS).

- **Debian 13.8 netinst.** Detected Debian 13.x 64-bit. Proceeded directly to naming. The final summary proposed two cores, 2 GiB RAM, a 20 GB split disk and NAT. Creation ended with manual installation and tools guidance.
- **Ubuntu Server 24.04.5.** Detected the 64-bit server edition. The wizard still requested other media for Easy Install. Next opened manual OS selection with Ubuntu 64-bit selected. Detection alone cannot authorize automation.
- **Ubuntu Desktop 24.04.5.1.** Detected Ubuntu 64-bit 24.04.5 and explicitly offered Easy Install. The identity form blocked Next on blank input and asked for full name, user name, password and confirmation. Used generated test data. The review proposed 4 GiB, two cores, 20 GB, NAT, customization and auto-start. Finished the wizard, acknowledged nested execution and swap warnings and reached the Ubuntu boot screen. The summary later showed extra installation media. Tools, first login and completion of unattended installation were **not verified**. The disposable VM was powered off after exercising the console.

### Remaining Workstation comparison


These **documented** workflows still require deeper testing beyond the surfaces above. The [scope matrix](FEATURES.md) includes each of the nineteen guide chapters.

| Workflow | Craft treatment and acceptance test |
| --- | --- |
| Typical and custom creation, assisted OS setup | Short review for a recognized installer. Expand version, device, disk and firmware options in place. Require only guest-relevant identity and edition fields. Test unsupported media, defaults and returning to manual installation without losing edits. |
| Library, tabs, previews and folders | A persistent tree and detachable Craft document tabs keep multiple consoles reachable. Reorder and reopen without losing keyboard focus or input capture state. |
| Snapshot manager, templates, linked clones and schedules | Use one branch view plus policy controls. Show what remains shared and which deletion would block another VM. |
| Virtual network editor | Show topology, address pools, forwarding and simulation as linked views. Distinguish global network changes from one NIC's changes. |
| Remote inventory, server roles and transfers | Represent each authorized connection as a separate root. Preview placement and transfer cost. Make differences between host and guest permissions visible. |
| Tools, CLI and automation | Expose the same operation IDs and preflight decisions to GUI and automation. Exercise command-line parity and error recovery separately from graphical reachability. |

## Interoperability findings

1. A VirtualBox export with a single declared NAT network also contained a device element with the same local name in the inherited namespace. The first BoxCraft reader reported two networks. A synthetic regression reproduced the mismatch. Counting declarations under their sections produced one system, one disk and one network in both the CLI and desktop.
2. The Debian ISO was renamed locally. BoxCraft still suggested Debian and x86-64 from the volume label, displayed editable resource defaults and reached the BIOS installer menu through KVM. No OS was installed. The VirtualBox wizard offered a more specific version and an automated path. Keep detection precision and automation readiness separate.
3. BoxCraft's small owned boot guest displayed a banner and powered off through the live path. This verifies a real CPU and console path. It does not establish compatibility with an installed desktop OS.

## Remaining coverage

Do not mark a reference feature complete from a menu item. Record reference version, mode, test data, prerequisites, user actions, resulting state, error handling and keyboard path. Test each relevant action with no selection, one VM and a group, then stopped, running, paused and saved states. Exercise low storage, missing media, denied permissions and an interrupted operation. Repeat on Windows and Linux with authorized Workstation Pro distributions. Use isolated hosts for USB, bridge, encryption and remote-server tests. Proprietary extensions, hosted services, paid media and external accounts require separate authorized fixtures.
