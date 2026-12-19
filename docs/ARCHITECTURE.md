# Architecture

## Current workspace

Follow the workspace, command and dependency boundaries used by [CADCraft](https://github.com/storytold/cadcraft), [DeckCraft](https://github.com/storytold/deckcraft) and [StencilCraft](https://github.com/storytold/stencilcraft). BoxCraft owns its domain. A native Rust manager can use a system-installed virtual machine monitor for firmware, virtual devices and a console. That keeps an early release small enough to test against real guests.

| Package | Boundary | Inputs and outputs |
| --- | --- | --- |
| boxcraft-model | L0, no filesystem or host calls | Definition, UUID, network intent and library invariants |
| boxcraft-host | L1, native adapter | Host discovery, explicit VM check and disposable process handle |
| boxcraft-io | L1, persistence and formats | Locked atomic inventory, bounded ISO label and appliance descriptor readers |
| boxcraft-engine | L2, common operations | Manager, setup suggestions, creation, updates, removal and live launch |
| boxcraft-cli | L3, headless client | Arguments and JSON, read-only JSON-RPC over stdio |
| boxcraft-ui-egui | L4, desktop interaction | Selection, editing, suite theme, native picker and live session status |
| boxcraft | L5, app entry | Native window, library and optional setup media |
| xtask | Build tooling | Layer rules and scope ledger checks |

All packages forbid unsafe code. Native calls cross audited dependency APIs. The UI never builds a hypervisor command. Keep the headless dependency tree free of UI toolkits. `cargo xtask layers` uses craft-xtask to enforce those boundaries.

## Native execution

| Host | Today | Intended provider boundary |
| --- | --- | --- |
| Linux x86-64 | [KVM](https://docs.kernel.org/virt/kvm/api.html) API check, empty VM probe, real QEMU/KVM live boot | KVM provides CPU virtualization. A [QEMU](https://www.qemu.org/docs/master/system/invocation.html) process supplies firmware, machine model, optical drive and GTK console. Evaluate libvirt for persistent resources, access control and reconnect. |
| Linux arm64 | KVM probe and empty VM check implemented, untested here | Probe GIC, IPA limits, guest firmware and supported device profiles before enabling a native Arm boot path. |
| Windows | Planned status only | [Hyper-V management](https://learn.microsoft.com/en-us/windows-server/virtualization/hyper-v/powershell) for managed VMs and switches. [Windows Hypervisor Platform](https://learn.microsoft.com/en-us/virtualization/api/hypervisor-platform/hypervisor-platform) for a separate process-owned machine model where useful. Report the actual mode. |
| macOS | Planned status only | Prefer [Virtualization.framework](https://developer.apple.com/documentation/virtualization) for supported configurations. Evaluate [Hypervisor.framework](https://developer.apple.com/documentation/hypervisor) when a lower-level VMM is justified. Verify entitlements, architecture and restore-image eligibility. |
| FreeBSD | Planned status only | Evaluate bhyve and the platform device APIs. Keep unsupported-host diagnostics explicit. |

For Linux, `host` opens the KVM device and checks API version 12. `check` separately issues VM creation, then drops the descriptor. Neither proves guest compatibility. `live` uses a separate process with explicit KVM acceleration, host CPU model, Q35, VGA and read-only raw optical media. It passes an absolute local path, escapes QEMU option delimiters and uses no shell. The console is owned by QEMU. A CLI caller waits for exit. The desktop polls one child while open. Closing the desktop leaves an open console running, with no reattachment in this prototype. There is no automatic emulation fallback, VM service or persistent power-state record.

## Inventory v1

The default file is `library.boxcraft.json` in the user's local data directory from `ProjectDirs("ai", "storyteller", "BoxCraft")`. Both clients accept `--library PATH`. Use a private, trusted local directory. A missing file opens an empty inventory. An invalid document, unknown version or unknown field fails closed.

```json
{
  "version": 1,
  "library": {
    "machines": [{
      "id": "75aba790-1d19-42f9-ae20-da92bc59fd15",
      "config": {
        "name": "QA desktop",
        "guest": "Fedora",
        "cpus": 2,
        "memory_mib": 4096,
        "disk_gib": 40,
        "network": "disconnected"
      }
    }]
  }
}
```

The format stores requested resources only. No media paths, passwords or runtime state. UUIDs are non-nil and unique, names are unique after lowercasing and labels have at most 80 characters. Limit the document to 2 MiB and 1,024 machines. Apply a change to a copy, validate, lock a stable sibling `.lock` file, reread and compare with the original inventory, then replace via craft-atomic. The OS releases the advisory lock on close. Keep the lock file in place. Reload after conflicts or I/O failures, including an uncertain final flush. This scheme coordinates BoxCraft writers on a local filesystem. It cannot serialize arbitrary external editors.

## Protocols and formats

- `boxcraft-cli rpc` accepts newline-delimited JSON-RPC 2.0 from its parent. `machine.list` reloads the library and `host.info` probes host availability. Omit params or send an empty array or object. No writes, dynamic path arguments, shell execution or network listener. Limit each line to 65,536 bytes and batches to four items. Oversized lines receive an error and close the session.
- `plan` reads a bounded primary volume descriptor and falls back to the file name. A suggestion is never execution permission. See [guided setup](GUIDED-SETUP.md).
- `inspect` reads up to 4 MiB plus one TAR header. For OVA the first member must be a regular OVF descriptor inside that prefix. Canonicalize OVF namespaces, reject DTDs, limit XML depth, nodes and attributes. Never extract, follow references or assert archive integrity. Full import requires separate manifest verification, path containment, disk-chain validation, quota checks and an explicit conversion plan.

## Persistent design

Separate a portable **definition**, a host-specific **plan** and a leased **session**. A provider should report capability, limit, provenance and reason for each requested feature. Preflight the plan against host architecture, firmware, memory, free space, network grants, file ownership, secrets and device support. Show differences and require review after relevant changes. Use native management APIs or a supervised process with structured control. Never concatenate user-supplied shell text.

Keep the UI unprivileged. A future local service owns running sessions and performs narrow operations through authenticated IPC. Separate privileged network and device helpers by capability. Bind actions to machine ID, revision, caller and allowed operation. Check authorization again at execution time. Guest-originated requests, imported descriptors and remote responses remain untrusted. Avoid broad file access and arbitrary process launch from automation.

| Start state | Request | Success | Recovery |
| --- | --- | --- | --- |
| Defined or stopped | Start verified plan | Starting, then running on provider event | Release provisional resources, record reason and keep disks |
| Running | Pause or save | Paused or saved after all devices acknowledge | Roll back or clearly mark recovery required |
| Paused or saved | Continue or restore | Running after capability and state checks | Preserve last valid saved state |
| Running | Graceful shutdown | Stopping, then stopped on observed exit | Timeout with explicit force-off choice |
| Stopped or quiesced | Snapshot, clone or convert | Commit new disk graph after durable writes | Journal recovery, never delete a referenced parent |
| Any active session | Connection lost | Unknown until provider reconciliation | Match provider instance and lease before allowing another start |

Keep crash-recoverable job journals separate from portable metadata. Create-new storage and independent backups precede destructive migrations. Treat guest disks, firmware variables, TPM state and secrets as a consistency group. Test recovery at every commit boundary with synthetic fixtures.
