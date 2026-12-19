# Persistent disks, snapshots and clones

A machine definition costs only its inventory entry. A **live ISO** starts a disposable guest without a writable disk. A **disk guest** can install an operating system and keep its changes between boots. The Linux x86-64 provider uses a separate sparse QCOW2 image for each machine.

Install QEMU with KVM support and `qemu-img`. UEFI guests also need a matching raw OVMF code and variable template pair. See [host setup](HOSTS.md) and [console controls](CONSOLE.md). Use a private local library on a filesystem with enough room for the eventual disk contents and snapshots.

## Install manually and boot from disk

Build the CLI with `cargo build --locked -p boxcraft-cli`. These examples use the default inventory. Use the same `--library PATH` in both the desktop and CLI if you choose another location.

```sh
cli=target/debug/boxcraft-cli
"$cli" create "Debian lab" --iso /path/to/debian.iso --disk-gib 30 --firmware bios
```

Set `id` to the machine ID returned by create. The disk command returns a separate disk ID and the storage directory. Keep using the **machine ID** for subsequent commands.

```sh
id=REPLACE_WITH_MACHINE_UUID
"$cli" disk "$id"
"$cli" start "$id" --installer /path/to/debian.iso
"$cli" status "$id"
```

Open the running machine in the desktop and follow the installer. The ISO is read-only and gets first boot priority once. The installer can overwrite the writable virtual disk. Only supply installer media again when you intend to boot from it. After the guest shuts down, start the installed system with `"$cli" start "$id"`.

[Guided installation](GUIDED-SETUP.md) allocates its own new disk. Leave the definition diskless for that workflow. BoxCraft refuses to run the unattended installer against an existing disk.

## Take and restore a snapshot

Power off a BIOS guest first. Pausing the CPUs keeps the disk in use. A snapshot records disk contents only. Memory, guest devices, host settings and network preferences stay outside it. UEFI snapshots are unavailable because restoring a disk without its corresponding firmware variables could leave an inconsistent guest.

```sh
"$cli" snapshot "$id" create "Before upgrade"
"$cli" snapshot "$id" list
```

Start the guest, make a change, then shut it down. **Restoring discards every disk change made since the chosen snapshot, including saved files.** Take a second snapshot before restoring if you want to keep the current disk state.

```sh
"$cli" snapshot "$id" restore "Before upgrade" --confirm
```

To discard a saved point, use `"$cli" snapshot "$id" delete "Before upgrade" --confirm`. Deleting it leaves the active disk contents in place.

Each image supports up to 128 named snapshots. Names start with an ASCII letter, may contain ASCII letters, digits, spaces, dots, underscores and dashes, and must fit within 64 characters with no trailing space. Snapshots share the original disk file. Losing that file loses the snapshots too.

## Make an independent copy

```sh
"$cli" clone "$id" "Debian test branch"
```

The source must be powered off. BoxCraft measures the required space, converts the current guest-visible sectors to a new standalone image and compares both disks before registering the copy. UEFI clones receive an independent copy of the variable store. The new machine has its own machine and disk IDs. BoxCraft derives a new virtual MAC address from the machine ID and clears host port forwarding rules. Snapshot history and running state stay with the original.

The installed OS still contains the original accounts, host keys and hostname. Review those identities before connecting a clone to a network.

## Reach a guest service over NAT

Power off the machine before changing its network mode or rules. This example forwards TCP port 2222 on the host to port 22 in the guest, then displays the saved rules.

```sh
"$cli" edit "$id" --network nat
"$cli" forward "$id" --rule tcp:2222:22
"$cli" forward "$id"
```

Start the guest and connect to `127.0.0.1:2222` on the host once the guest SSH service is listening. Each rule binds only to IPv4 loopback. Choose TCP or UDP, a host port from 1024 to 65535 and a guest port from 1 to 65535. Each protocol and host port pair must be unique within the machine. A port in use by another process can prevent startup.

Each edit replaces the entire list. Repeat `--rule` in one command to save up to 32 rules, or use `"$cli" forward "$id" --clear` to remove all of them. Disconnected mode keeps the rules inactive. Disposable ISO sessions and guided installation leave networking disabled.

## Where the files live

For an inventory called `lab.json`, storage lives under `lab.json.machines/<machine-uuid>/`. The directory is private to the current user.

| File | Purpose |
| --- | --- |
| `disk.qcow2` | Guest sectors and any internal BIOS disk snapshots |
| `vars.fd` | Writable UEFI variables private to this guest, present for UEFI only |
| `spec.json` | Machine and disk identity, boot profile, firmware choice and the advisory lock used during setup and offline operations |
| `runtime.json`, `qemu.pid` and local sockets | Session metadata and control channels for reconnecting to QEMU |

Existing version 1 inventories remain readable. The next successful write upgrades the inventory to version 2. The disk records resolved architecture, firmware and logical capacity when allocated. These settings become fixed while attached. Removing a machine from the library preserves its files. Keep backups of the inventory and corresponding powered-off machine directories together. Re-registering an arbitrarily removed disk is outside the current workflow.

A sparse image grows as the guest writes. BoxCraft checks for 1 GiB of free space before allocation or snapshot creation. Cloning requires the estimated image size plus that reserve. The logical capacity remains unreserved. Monitor actual free space, especially when keeping multiple snapshots.

## Failure and recovery

- **Disk busy** means another operation may hold the metadata lease or QEMU may still own the image. Check the machine status and reconnect or shut down the guest. Keep lock files in place.
- **Interrupted allocation** can leave a complete disk directory next to a definition that still has no disk. Reload the library. If the original definition is still present, `"$cli" disk "$id" --recover` checks the saved identity, boot settings, firmware and image before attaching it. This command never reruns installation.
- **Incomplete staging** directories beginning with `allocating-` are outside the published machine path. BoxCraft never boots their contents. Preserve any files you need to inspect before removing abandoned data.
- **Damaged or missing files** require investigation. The managed path rejects redirected directories, linked files, backing chains and unexpected disk formats. Preserve the inventory and machine directory before attempting repair. Repeating allocation never overwrites an existing machine directory.

## Verification

Run these opt-in tests with `qemu-img`, `qemu-io`, QEMU with TCG and a supported OVMF pair. The smoke script also uses KVM. Fixtures and test disks are created in temporary directories.

```sh
cargo test --locked -p boxcraft-engine --test it storage:: -- --ignored
cargo test --locked -p boxcraft-engine --lib network:: -- --ignored
scripts/smoke-disk.sh
```
