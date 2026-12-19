# Installer catalog

**Download ISO** is available from the manager and new machine form. The list defaults to the host architecture and includes legacy x86 options on x86 PCs. Switch to all architectures to prepare media for another computer. Search, inspect source and size, then download or verify a cached file. SHA-256 verification completes before BoxCraft opens guided setup. The user reviews settings and starts the VM separately.

![The ISO browser filtered to x86 images on a Linux PC. Previously downloaded files have a Verify action.](catalog.png)

The CLI can perform the same steps without a GUI.

```sh
target/debug/boxcraft-cli catalog
target/debug/boxcraft-cli download alpine-32 ./Media
target/debug/boxcraft-cli download freedos ./Media
target/debug/boxcraft-cli plan ./Media/FD14LIVE.iso
```

The desktop uses a Media directory beside the selected inventory. It writes a temporary file on that filesystem, enforces a byte cap and checks the pinned digest while streaming. Cancellation takes effect on the next progress update. A concurrent download cannot replace the destination. A mismatched existing file remains untouched. To recover, move that file aside or choose a new location with the CLI. Live boot accepts user-supplied media independently and does not reauthenticate the ISO on every launch.

## Pinned sources reviewed 2026-12-19

| Family | Architecture | Release evidence |
| --- | --- | --- |
| Ubuntu Desktop and Server LTS | x86-64, Arm64 | [Ubuntu releases](https://releases.ubuntu.com/24.04/SHA256SUMS) and [Arm images](https://cdimage.ubuntu.com/releases/24.04/release/SHA256SUMS) |
| Debian 13.8 netinst | x86-64, Arm64 | [amd64](https://cdimage.debian.org/debian-cd/current/amd64/iso-cd/SHA256SUMS) and [arm64](https://cdimage.debian.org/debian-cd/current/arm64/iso-cd/SHA256SUMS) |
| Alpine Standard 3.25.1 | x86, x86-64, Arm64 | [x86](https://dl-cdn.alpinelinux.org/alpine/v3.25/releases/x86/latest-releases.yaml), [x86-64](https://dl-cdn.alpinelinux.org/alpine/v3.25/releases/x86_64/latest-releases.yaml) and [Arm64](https://dl-cdn.alpinelinux.org/alpine/v3.25/releases/aarch64/latest-releases.yaml) |
| FreeDOS 1.4 LiveCD | x86 BIOS | [FreeDOS release](https://www.freedos.org/download/) and [published ZIP checksums](https://www.ibiblio.org/pub/micro/pc-stuff/freedos/files/distributions/1.4/verify.txt) |

The [catalog source](../crates/io/src/images.rs) is bundled data. No remote index runs at startup. Release URLs can expire, particularly Debian's current directory. For each update compare the vendor checksum, expected byte count, actual media label, CPU and firmware suggestion. For FreeDOS verify the archive before opening it with craft-zip, then recheck the extracted ISO against the independently recorded inner digest. The only accepted member is the named ISO. Reserve space for both files. Download pins verify matching content, without proving publisher identity or installer support. No OS binaries are redistributed.
