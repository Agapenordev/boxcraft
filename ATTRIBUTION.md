# Attribution

BoxCraft code, documentation, test descriptors and the small BIOS smoke guest were authored for this project. The desktop uses the icon catalog, theme, fonts and components supplied through [craft-libs](https://github.com/storytold/craft-libs). The setup screenshot shows BoxCraft with a synthetic inventory and a locally renamed Debian installer. No vendor UI artwork, install images or guest binaries are included.

The workspace layout follows Storytold's [CADCraft](https://github.com/storytold/cadcraft), [DeckCraft](https://github.com/storytold/deckcraft) and [StencilCraft](https://github.com/storytold/stencilcraft). The standard license texts follow the CADCraft template. Cargo.lock records the Rust dependency sources. Preserve the applicable upstream notices and review transitive licenses before binary distribution.

Oracle VirtualBox and VMware Workstation Pro are independent reference products. See [the behavior sources](docs/FEATURES.md). The optional QEMU executable is supplied by the host. BoxCraft does not bundle QEMU, system firmware, guest tools or OS installers.
