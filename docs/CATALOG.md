# Installer catalog

**Download ISO** is available from the manager and new machine form. Verified downloads default to the host architecture and include legacy x86 options on x86 PCs. Vendor links open in the browser. Switch to all architectures to prepare media for another computer. Popular installers appear first; earlier releases remain available. Search, inspect source and size, then download or use a cached file. SHA-256 verification completes before BoxCraft opens guided setup. The user reviews settings and starts the VM separately.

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
| Ubuntu Desktop and Server 26.10, 26.04.1 LTS, and 24.04 LTS | x86-64, Arm64 | [26.10](https://releases.ubuntu.com/26.10/SHA256SUMS) · [26.04](https://releases.ubuntu.com/26.04/SHA256SUMS) · [Arm images](https://cdimage.ubuntu.com/releases/) |
| Debian 13.8 netinst | x86-64, Arm64 | [amd64](https://cdimage.debian.org/debian-cd/current/amd64/iso-cd/SHA256SUMS) and [arm64](https://cdimage.debian.org/debian-cd/current/arm64/iso-cd/SHA256SUMS) |
| Alpine Standard 3.25.1 | x86, x86-64, Arm64 | [x86](https://dl-cdn.alpinelinux.org/alpine/v3.25/releases/x86/latest-releases.yaml), [x86-64](https://dl-cdn.alpinelinux.org/alpine/v3.25/releases/x86_64/latest-releases.yaml) and [Arm64](https://dl-cdn.alpinelinux.org/alpine/v3.25/releases/aarch64/latest-releases.yaml) |
| FreeDOS 1.4 LiveCD | x86 BIOS | [FreeDOS release](https://www.freedos.org/download/) and [published ZIP checksums](https://www.ibiblio.org/pub/micro/pc-stuff/freedos/files/distributions/1.4/verify.txt) |

## GNOME Boxes recommendations

The [upstream recommendations](https://gnome.pages.gitlab.gnome.org/gnome-boxes-logos/recommended-downloads.xml) reference operating-system families, mostly by osinfo-db ID, rather than providing checksummed downloads. BoxCraft covers the ten families through pinned downloads and vendor links. Versions are BoxCraft pins and are not necessarily the older builds mentioned upstream. This is not a mirror of the broader [osinfo-db](https://libosinfo.org/download/) search corpus. BoxCraft does not bundle that database, execute its install scripts, or treat its media URLs as verified downloads.

| Family | BoxCraft route |
| --- | --- |
| Fedora Workstation 45 and Fedora Silverblue 45 | Download for x86-64 or Arm64; [Fedora release checksums](https://dl.fedoraproject.org/pub/fedora/linux/releases/45/) |
| Rocky Linux 10.3 | Download the boot installer for [x86-64](https://dl.rockylinux.org/pub/rocky/10.3/isos/x86_64/) or [Arm64](https://dl.rockylinux.org/pub/rocky/10.3/isos/aarch64/); installation may need networking |
| openSUSE Leap 16.0 | Download the [versioned Agama installer](https://download.opensuse.org/pub/opensuse/distribution/leap/16.0/installer/iso/) for x86-64 or Arm64 |
| openSUSE Tumbleweed | Download the GNOME Live snapshot for [x86-64](https://download.opensuse.org/tumbleweed/iso/) or [Arm64](https://download.opensuse.org/ports/aarch64/tumbleweed/iso/); rolling snapshots can expire |
| Ubuntu and Debian | Verified downloads listed above |
| Red Hat Enterprise Linux | [Get media from Red Hat](https://developers.redhat.com/products/rhel/download); an account may be required |
| Endless OS | [Get the ISO and its detached signature from Endless](https://support.endlessos.org/en/installation/direct-download) |
| GNOME OS Nightly | [Get the rolling installer from GNOME](https://os.gnome.org/) |

For vendor links, pick the right guest architecture, verify the download as the vendor instructs, then use **New → Choose ISO**. BoxCraft’s architecture filter applies to its pinned downloads, not vendor links. Guided installation is unchanged.

## Browse the broader osinfo catalog

Opening **Download ISO** also loads the [osinfo-db 20260812 release](https://gitlab.com/libosinfo/osinfo-db/-/releases/v20260812) in the background. No separate download or folder selection is needed. BoxCraft verifies and caches the small upstream metadata archive, then reads the installer references without extracting files or executing install scripts. Verified, built-in downloads remain available when offline or if the upstream catalog cannot load. The catalog is not fetched at app startup and is not bundled with BoxCraft.

Search names and use the architecture filter as usual. The **More downloads** section lists x86, x86-64 and Arm64 HTTPS media references. These are links, not checksum-pinned ISOs: some may be stale or unsupported. BoxCraft does not apply GNOME Boxes’ release or end-of-life filters or its app-specific metadata overlays. **Download** opens your browser; verify media with its publisher before using **New → Choose ISO**.

From the CLI, `boxcraft-cli catalog --osinfo` uses the same automatic fetch and cache. To read a separately obtained and verified archive offline, unpack it and pass its root directory with `--osinfo-dir`. Plain `catalog` and `download` still use only the built-in pins.

The [catalog source](../crates/io/src/images.rs) is bundled data. No remote index is fetched at startup. Release URLs can expire, particularly Debian's current directory. For each update compare the vendor checksum, expected byte count, actual media label, CPU and firmware suggestion. For FreeDOS verify the archive before opening it with craft-zip, then recheck the extracted ISO against the independently recorded inner digest. The only accepted member is the named ISO. Reserve space for both files. Download pins verify matching content, without proving publisher identity or installer support. No OS binaries are redistributed.
