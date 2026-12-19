# Installer catalog

**Download ISO** is available from the manager and new machine form. Verified downloads default to the host architecture and include legacy x86 options on x86 PCs. Vendor links open in the browser. Switch to all architectures to prepare media for another computer. Search, inspect source and size, then download or verify a cached file. SHA-256 verification completes before BoxCraft opens guided setup. The user reviews settings and starts the VM separately.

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

## GNOME Boxes recommendations

The [upstream recommendations](https://gnome.pages.gitlab.gnome.org/gnome-boxes-logos/recommended-downloads.xml) reference operating-system families, mostly by osinfo-db ID, rather than providing checksummed downloads. BoxCraft covers the ten families through pinned downloads and vendor links. Versions are BoxCraft pins and are not necessarily the older builds mentioned upstream. This is not a mirror of the broader [osinfo-db](https://libosinfo.org/download/) search corpus. BoxCraft does not bundle that database, execute its install scripts, or treat its media URLs as verified downloads.

| Family | BoxCraft route |
| --- | --- |
| Fedora Workstation 44 and Fedora Silverblue 44 | Download for x86-64 or Arm64; [Fedora release checksums](https://dl.fedoraproject.org/pub/fedora/linux/releases/44/) |
| Rocky Linux 10.3 | Download the boot installer for [x86-64](https://dl.rockylinux.org/pub/rocky/10.3/isos/x86_64/) or [Arm64](https://dl.rockylinux.org/pub/rocky/10.3/isos/aarch64/); installation may need networking |
| openSUSE Leap 16.0 | Download the [versioned Agama installer](https://download.opensuse.org/pub/opensuse/distribution/leap/16.0/installer/iso/) for x86-64 or Arm64 |
| openSUSE Tumbleweed | Download the GNOME Live snapshot for [x86-64](https://download.opensuse.org/tumbleweed/iso/) or [Arm64](https://download.opensuse.org/ports/aarch64/tumbleweed/iso/); rolling snapshots can expire |
| Ubuntu and Debian | Verified downloads listed above |
| Red Hat Enterprise Linux | [Get media from Red Hat](https://developers.redhat.com/products/rhel/download); an account may be required |
| Endless OS | [Get the ISO and its detached signature from Endless](https://support.endlessos.org/en/installation/direct-download) |
| GNOME OS Nightly | [Get the rolling installer from GNOME](https://os.gnome.org/) |

For vendor links, pick the right guest architecture, verify the download as the vendor instructs, then use **New → Choose ISO**. BoxCraft’s architecture filter applies to its pinned downloads, not vendor links. Guided installation is unchanged.

## Browse the broader osinfo catalog

To browse the operating-system database used by Boxes, obtain the **osinfo-db** release archive (not the libosinfo library or the osinfo-db-tools) from the [official project download page](https://libosinfo.org/download/). Follow the publisher's verification instructions. On macOS, unpack the verified archive with Archive Utility or `tar -xf ~/Downloads/osinfo-db-<release>.tar.xz` in an empty folder. No Homebrew, Linux system directory or libosinfo installation is required.

In BoxCraft, select **Download ISO → Browse local osinfo catalog** and choose the unpacked `osinfo-db-<release>` folder containing `os/`. You can search names and change the architecture filter. The result lists x86, x86-64 and Arm64 HTTPS media references. This browses the database you chose, not GNOME Boxes’ extra recommendations or metadata overlays. BoxCraft does not apply Boxes’ release or end-of-life filters, so entries may be old, unavailable or unsupported. Other architectures, non-HTTPS URLs and installation scripts are not used. No catalog is fetched at startup and no image is downloaded automatically; **Open external link** opens your browser. Verify the download with its publisher before choosing the local file in BoxCraft.

For the same browse-only listing in the CLI:

```sh
boxcraft-cli catalog --osinfo-dir /path/to/unpacked/osinfo-db
```

The existing `catalog` and `download` commands still operate on the built-in verified pins.

The [catalog source](../crates/io/src/images.rs) is bundled data. No remote index runs at startup. Release URLs can expire, particularly Debian's current directory. For each update compare the vendor checksum, expected byte count, actual media label, CPU and firmware suggestion. For FreeDOS verify the archive before opening it with craft-zip, then recheck the extracted ISO against the independently recorded inner digest. The only accepted member is the named ISO. Reserve space for both files. Download pins verify matching content, without proving publisher identity or installer support. No OS binaries are redistributed.
