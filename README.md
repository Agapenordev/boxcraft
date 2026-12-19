# BoxCraft

## Oracle can change its plans. Your lab should keep running.

**BoxCraft is a Rust alternative to VirtualBox for people who want to keep their VMs on their own machines.**

You spent years building a lab. A Windows guest for one stubborn app. A Linux box you can break before lunch. A whole network on a laptop. You shouldn’t need a roadmap from Oracle to know whether you can keep using it.

In December 2026, [reports raised questions about Oracle’s commitment to VirtualBox](https://www.phoronix.com/news/Oracle-VirtualBox-Apparent-End). [Former VirtualBox developers are exploring a future under a new name](https://github.com/VirtualBox/virtualbox/issues/1053#issuecomment-7803905138). Oracle hasn’t announced an end-of-life date in those reports. We’re building an independent way forward.

Our goal is a familiar machine manager, a short path from ISO to desktop and the freedom to move a lab between hosts. BoxCraft pairs native virtualization with a Craft interface and a scriptable Rust engine. No BoxCraft account. No cloud service between you and the Start button.

**Try it with a live ISO today. Keep your existing VMs where they are.** BoxCraft can already inspect a VirtualBox appliance export. Migration of installed machines is still ahead.

Explore [the product spec](docs/SPEC.md), [guided setup](docs/GUIDED-SETUP.md), [feature matrix](docs/FEATURES.md) and [hands-on reference audit](docs/REFERENCE-AUDIT.md).

![BoxCraft proposing editable hardware for Debian based on the ISO volume label](docs/guided-setup.png)

## What runs today

- Create, list, edit and remove machine **definitions** in the native Craft UI or CLI. Both clients use the same local inventory. Search by name or guest OS in the desktop.
- Pick a local ISO to suggest a guest OS, CPU, memory and disk size. Accept the summary or choose **Customize hardware**. Unknown images have a manual path.
- On Linux x86-64 with KVM, **boot a trusted BIOS-compatible live ISO** in a separate, system-installed QEMU GTK window. The optical drive is read-only. No network or writable guest disk is attached. Close that console to end the session.
- Report host capabilities, explicitly test KVM VM creation, preview OVF and descriptor-first OVA metadata, and query the inventory over read-only JSON-RPC.

This is an early scaffold. Disk size and network mode are saved intentions. A live boot cannot install a persistent guest. Automated installation, snapshots, integrated consoles and the Windows and macOS backends are planned. See the [roadmap](ROADMAP.md) for the first unattended install.

## Try it

Use Rust 1.95 or newer with Cargo, Git and a native linker. The first build fetches the pinned Craft libraries and desktop forks. A graphical session is needed for the desktop. The CLI and normal tests run without a display or hypervisor.

```sh
cargo run --locked
# Or open guided setup with an installer you already have
cargo run --locked -- --iso /path/to/installer.iso
# Or preview a local OVF or OVA via Inspect appliance
cargo run --locked -- --inspect /path/to/appliance.ova
```

On first run choose **Choose ISO**, check the proposed settings and click **Create machine**. To try live media, use **Boot live ISO**. The ISO path is kept in the current window only. Reopening a definition requires choosing media again. For live boot, make sure the current user can access `/dev/kvm` and `qemu-system-x86_64` with GTK and BIOS firmware is installed. The manager itself needs neither. Use trusted media and read [the security notes](SECURITY.md).

## Headless use

```sh
cargo build --locked -p boxcraft-cli
cli=target/debug/boxcraft-cli
"$cli" host
"$cli" check
"$cli" plan /path/to/installer.iso
"$cli" create "Linux lab" --iso /path/to/installer.iso --cpus 4
"$cli" list
"$cli" edit UUID --memory-mib 8192
"$cli" live UUID /path/to/installer.iso
"$cli" inspect /path/to/appliance.ova
printf '%s\n' '{"jsonrpc":"2.0","method":"machine.list","id":1}' | "$cli" rpc
```

Replace `UUID` with the ID returned by `create`. Use `--library PATH` in either client to work with a separate inventory. Commands emit JSON on stdout. The live command opens a graphical console and waits for it to exit. See [architecture and protocol details](docs/ARCHITECTURE.md).

## Develop and verify

```sh
cargo fmt --all --check
cargo xtask layers
cargo xtask parity
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
```

For a separate Linux x86-64 hardware smoke test, run `scripts/smoke-live.sh`. It builds an original bootable test CD in a temporary directory with GNU binutils and xorriso, then boots it through BoxCraft using KVM, QEMU GTK, Xvfb and xauth. It requires no downloaded guest image. The test guest writes a banner and powers itself off.

The [shared-library map](docs/CRAFT-LIBS.md) distinguishes integrated Craft dependencies from proposed protocol, format and codec integrations. See [attribution](ATTRIBUTION.md) for the project references. Licensed under [MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE).
