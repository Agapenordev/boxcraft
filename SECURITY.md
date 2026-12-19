# Security and data boundaries

BoxCraft is a development experiment. Use trusted local media, a trusted PATH, a private local library directory and an up-to-date host runtime. Run as a normal user. Do not rely on the experiment for containment of hostile workloads. There is no per-guest sandbox policy or resource enforcement beyond the selected backend settings.

- Live sessions have read-only installer media, no writable guest disk and no virtual NIC. Embedded Linux sessions are tied to the lifetime of the app. The CLI and other providers use separate windows. Read the [host-specific limits](docs/HOSTS.md).
- A guest can modify a physical device or access its contents and network when you opt into passthrough. Use spare devices only. USB addresses can change when replugged. Verify the selection before starting. Device eligibility is a preflight hint, never an isolation guarantee.
- Catalog network access starts only on explicit request. Check pinned hashes before updating the catalog. Screenshots contain guest pixels and may show sensitive information. Keep the library, media and screenshot directories private.
- Names and settings are plaintext. Keep secrets out of machine names, paths, labels and diagnostics. The read-only JSON-RPC endpoint exposes inventory and host information to its parent process.
- ISO hints and OVF previews have limited scope. They do not authenticate media, verify manifests, validate the entire archive or establish support for a guest.
- Keep sensitive reports private. Contact the maintainer privately with a minimal synthetic reproducer, revision, platform and impact. Do not publish private images, memory dumps, credentials or host details in public issues.
