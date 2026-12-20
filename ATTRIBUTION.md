# Attribution

BoxCraft code, documentation, test descriptors and the small BIOS smoke guest were authored for this project. The desktop uses the icon catalog, theme, fonts and components supplied through [craft-libs](https://github.com/storytold/craft-libs). The screenshots show BoxCraft with a synthetic inventory and an installed [Ubuntu Server 24.04.5 LTS](https://releases.ubuntu.com/24.04/) guest and live sessions of the [Debian 13.8 installer](https://www.debian.org/distrib/) and [FreeDOS 1.4 LiveCD](https://www.freedos.org/download/). Guest artwork and trademarks belong to their respective owners. No installer images, guest binaries or reference hypervisor screenshots are included.

The workspace layout follows Storytold's [CADCraft](https://github.com/storytold/cadcraft), [DeckCraft](https://github.com/storytold/deckcraft) and [StencilCraft](https://github.com/storytold/stencilcraft). The standard license texts follow the CADCraft template. Cargo.lock records the Rust dependency sources. Preserve the applicable upstream notices and review transitive licenses before binary distribution.

Oracle VirtualBox and VMware Workstation Pro are independent reference products. See [the behavior sources](docs/FEATURES.md). The optional QEMU executable is supplied by the host. BoxCraft does not bundle QEMU, system firmware, guest tools or OS installers.

## App icon

The BoxCraft tortoise illustration was supplied by Dylan Taylor for use as the app icon.

The icon uses a 112 px corner radius on a 512 px tile, matching StencilCraft. The macOS bundle uses the same artwork on a centered 412 px tile to match the suite’s Dock icon margins.

## Installer catalog data

The bundled [osinfo-db snapshot](crates/io/assets/osinfo-db/UPSTREAM.md) is distributed as a separate, unmodified GPL-2.0-or-later resource. The BoxCraft source remains under MIT or Apache-2.0.

## Guest icons

The catalog identifies Debian with the [Debian Open Use Logo, without lettering](https://www.debian.org/logos/openlogo-nd.svg),
copyright © 1999 Software in the Public Interest, Inc., used under [CC BY-SA 3.0 Unported](https://creativecommons.org/licenses/by-sa/3.0/).
The bundled SVG omits Illustrator metadata and the external DTD; the artwork is unchanged.
The other guest badges use Craft's glyphs or initials; no third-party endorsement or guest support is implied.
No VirtualBox artwork or Microsoft Windows flag is bundled.
