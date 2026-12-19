# BoxCraft

## Oracle can change its plans. Your lab should keep running.

**BoxCraft is a Rust alternative to VirtualBox for people who want to keep their VMs on their own machines.**

You spent years building a lab. A Windows guest for one stubborn app. A Linux box you can break before lunch. A whole network on a laptop. You shouldn’t need a roadmap from Oracle to know whether you can keep using it.

In December 2026, [reports raised questions about Oracle’s commitment to VirtualBox](https://www.phoronix.com/news/Oracle-VirtualBox-Apparent-End). [Former VirtualBox developers are exploring a future under a new name](https://github.com/VirtualBox/virtualbox/issues/1053#issuecomment-7803905138). Oracle hasn’t announced an end-of-life date in those reports. We’re building an independent way forward.

Our goal is a familiar machine manager, a short path from ISO to desktop and the freedom to move a lab between hosts. BoxCraft pairs native virtualization with a Craft interface and a scriptable Rust engine. No BoxCraft account. No cloud service between you and the Start button.

**Try it with a live ISO today. Keep your existing VMs where they are.** BoxCraft can already inspect a VirtualBox appliance export. Migration of installed machines is still ahead.

![Debian 13 installer boot menu running in BoxCraft with guest input captured and the Ctrl+Alt release hint visible](docs/guest-debian.png)

## From the library to a live guest

Choose **Download ISO** to browse [ten images](docs/CATALOG.md) across Ubuntu, Debian, Alpine and FreeDOS. BoxCraft checks the download against a pinned SHA-256 digest. Already have an installer? Choose **New → Choose ISO**. Review the suggested OS, architecture and resources, or open **Customize hardware**. Then choose **Create machine → Start live ISO**.

![BoxCraft manager showing the selected machine, hardware summary and a live preview of the Debian installer](docs/manager.png)

**Click inside the guest to type. Press Ctrl+Alt to get back out.** The toolbar stays within reach. Pause and resume, send Ctrl+Alt+Del, save a full-resolution PNG or request a shutdown. Reset and power-off ask for confirmation. Use **Manager** to leave the VM running and **Show console** to pick up where you left off. With input released, F11 toggles full screen.

![FreeDOS 1.4 LiveCD running in BoxCraft on the legacy x86 BIOS profile](docs/guest-freedos.png)

### What the Screenshot button saves

Only the guest display goes into the PNG. Click either image for the original resolution.

| Debian 13.8 installer · 1280 × 800 | FreeDOS 1.4 shell · 720 × 400 |
| --- | --- |
| [![Language selection in the graphical Debian installer](docs/debian-installer.png)](docs/debian-installer.png) | [![FreeDOS shell after running ver and dir](docs/freedos-shell.png)](docs/freedos-shell.png) |

## What runs today

- **Linux x86-64** runs one live guest at a time using KVM and QEMU. We booted Debian 13.8 with BIOS and UEFI, 32-bit Alpine Linux with BIOS and FreeDOS 1.4 through its live shell. The [console notes](docs/CONSOLE.md) cover input, power controls and known gaps.
- The Craft desktop and CLI share a local library. Create, search, edit and remove definitions. Inspect OVF and descriptor-first OVA metadata. Query the inventory over read-only JSON-RPC.
- **Experimental** Hyper-V and Apple Virtualization.framework adapters open native console windows. They still need testing on those hosts. Linux USB and spare VFIO GPU assignment also need physical hardware tests. See [host setup](docs/HOSTS.md).

**Live sessions are disposable.** The ISO is read-only. There is no writable guest disk or network adapter. Disk and network settings describe the machine you plan to build. Closing BoxCraft asks before powering off an embedded VM. Persistent installation, unattended setup and snapshots are on the [roadmap](ROADMAP.md).

Explore the [product spec](docs/SPEC.md), [guided setup](docs/GUIDED-SETUP.md), [feature matrix](docs/FEATURES.md) and [hands-on reference audit](docs/REFERENCE-AUDIT.md).

## Try it

Use Rust 1.95 or newer with Cargo, Git and a native linker. The first build fetches the pinned Craft libraries and desktop forks. A graphical session is needed for the desktop. The CLI and normal tests run without a display or hypervisor.

```sh
cargo run --locked
# Or open guided setup with an installer you already have
cargo run --locked -- --iso /path/to/installer.iso
# Or preview a local OVF or OVA via Inspect appliance
cargo run --locked -- --inspect /path/to/appliance.ova
```

For Linux live boot, make sure your account can access `/dev/kvm` and install `qemu-system-x86_64` with VNC support and SeaBIOS. UEFI requires OVMF. The desktop renders the console locally over a private socket. The CLI uses QEMU GTK. The manager itself needs no hypervisor. ISO selection lasts for the current window. Choose media again after reopening a definition. Use trusted media and read [the security notes](SECURITY.md).

## Command line

```sh
cargo build --locked -p boxcraft-cli
cli=target/debug/boxcraft-cli
"$cli" host
"$cli" check
"$cli" catalog
"$cli" download alpine-32 ./Media
"$cli" devices
"$cli" plan /path/to/installer.iso
"$cli" create "Linux lab" --iso /path/to/installer.iso --cpus 4
"$cli" list
"$cli" edit UUID --memory-mib 8192
"$cli" live UUID /path/to/installer.iso
"$cli" inspect /path/to/appliance.ova
printf '%s\n' '{"jsonrpc":"2.0","method":"machine.list","id":1}' | "$cli" rpc
```

Replace `UUID` with the ID returned by `create`. Use `--library PATH` in either client to work with a separate inventory. Commands emit JSON on stdout. The live command opens a graphical console and waits for it to exit. See [architecture and protocol details](docs/ARCHITECTURE.md).

## Connect an MCP client

Build the CLI above, then configure a local stdio server with the absolute path to `boxcraft-cli` and the argument `mcp`. For a dedicated lab use `--library /absolute/path/to/lab.json mcp`. See the [client configuration and tool list](docs/MCP.md).

The six default tools let a client inspect host capabilities, machines, status, snapshots and the ISO catalog. Two JSON resources expose the library and catalog. Add `--allow-capture` to share guest screens or `--allow-write` to allow machine creation, disk allocation, boot, power and snapshot operations. Each grant covers the selected library. Only enable them for a client you trust.

## Develop and verify

```sh
cargo fmt --all --check
cargo xtask layers
cargo xtask parity
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
```

For a separate Linux x86-64 hardware smoke test, run `scripts/smoke-live.sh`. It builds an original bootable test CD in a temporary directory with GNU binutils and xorriso, then boots it through BoxCraft using KVM, QEMU GTK, Xvfb and xauth. It requires no downloaded guest image. The test guest writes a banner and powers itself off.

When the interface changes, [refresh the screenshots](docs/SCREENSHOTS.md) using the same live guests.

The [shared-library map](docs/CRAFT-LIBS.md) distinguishes integrated Craft dependencies from proposed protocol, format and codec integrations. See [attribution](ATTRIBUTION.md) for the project references. Licensed under [MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE).
