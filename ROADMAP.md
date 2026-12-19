# BoxCraft roadmap

The [feature matrix](docs/FEATURES.md) tracks scope. A milestone is complete only when its acceptance tests run on the named hardware. Sequence by what a user can finish.

| Milestone | User outcome | Exit demonstration |
| --- | --- | --- |
| M0 · experiment | Plan a VM, save a definition and try a trusted ISO. | Create in the Craft UI, verify via CLI, reopen with the same ID, and boot read-only x86 live media on Linux KVM. Show a useful diagnostic when KVM is missing. |
| M1 · first installed guest | Guided setup takes Ubuntu Server from ISO to login. | On a clean Linux x86-64 host, create a private disk, install unattended, reconnect after manager restart, eject, reboot and confirm a persistent guest marker. Also complete a manual install. |
| M2 · everyday workstation | Run persistent desktops on native providers and move a lab between hosts. | Test Windows 11 and Linux guest setup, macOS Arm guests where supported, console, networking, snapshots, clones, guest tools and appliance exchange. Publish supported combinations and losses. |
| M3 · advanced labs | Operate, protect and automate several interacting machines. | Exercise network shaping, specialist peripherals, accelerated rendering, protected VMs, recordings, background jobs, guest automation and API access. |
| M4 · connected environments | Move workloads across managed hosts, clouds and local clusters. | Test remote inventory and roles, transfers, cloud workflows, shared services, physical migration, containers and Kubernetes. Repeat the reference audit including historical workflows. |

## M1 execution plan

Begin each item with the negative test. Land a runnable operation in the shared engine and expose it through the CLI before adding the desktop action. Record the fixture, version and actual outcome against the matrix ID.

1. **Define the installation plan** (VM01, VM02). Extend the ISO probe with trusted content signatures, boot catalogs and versioned Ubuntu Server support. Reject mismatched architecture or ambiguous editions. Preserve edits when recomputing defaults. See [guided setup](docs/GUIDED-SETUP.md).
2. **Own a disk safely** (DISK01, DISK03). Implement a private per-VM directory, free-space check, create-new allocation, media ID, exclusive lease and recovery journal. An interrupted allocation must leave an existing file intact. Update the library schema with a tested migration.
3. **Supervise the guest** (RUN02, RUN06, DEV03, DEV04). Compare direct QEMU with libvirt on the same fixture. Carry the live console’s lifecycle controls across manager restarts. Add explicit boot order and reconnect. Kill only the manager and verify exactly one VM remains.
4. **Wire a console and basic network** (VIEW01, VIEW04, NET01, NET02). Preserve [display and input behavior](docs/CONSOLE.md) across installer reboots. Support opt-in NAT. Verify offline installation without network access. Prove that no external listener appears by default.
5. **Render and consume one recipe** (VM02). Build a local, private seed. Reopen the job across guest restarts, detach the installer, verify first login, remove secrets and report errors without retrying disk setup.
6. **Finish the desktop flow** (LIB02, LIB05, VM01). Review the computed plan, offer a single install action, manual fallback, progress, cancellation and recovery. Save repeatable evidence for a successful install and a failure after allocation.

Later milestones retain all unmapped Workstation Pro behavior. Re-prioritization changes the delivery order, never the parity target.
