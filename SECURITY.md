# Security and data boundaries

BoxCraft is a development experiment. Use trusted local media, a trusted PATH, a private local library directory and an up-to-date host runtime. Run as a normal user. Do not rely on the experiment for containment of hostile workloads. There is no per-guest sandbox policy or resource enforcement beyond the selected backend settings.

- A live session uses an external QEMU process. It gets read-only optical media, no writable guest disk and no NIC. Guest changes are disposable. Closing the desktop does not stop an existing console.
- Names and settings are plaintext. Keep secrets out of machine names, paths, labels and diagnostics. The read-only JSON-RPC endpoint exposes inventory and host information to its parent process.
- ISO hints and OVF previews have limited scope. They do not authenticate media, verify manifests, validate the entire archive or establish support for a guest.
- Keep sensitive reports private. Contact the maintainer privately with a minimal synthetic reproducer, revision, platform and impact. Do not publish private images, memory dumps, credentials or host details in public issues.
