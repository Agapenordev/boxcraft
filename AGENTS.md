# BoxCraft contributor notes

Read [the specification](docs/SPEC.md), [guided setup](docs/GUIDED-SETUP.md), [the feature matrix](docs/FEATURES.md) and [the architecture](docs/ARCHITECTURE.md) before changing a workflow. Keep implementation claims separate from the full Workstation Pro scope. Update the relevant matrix rows with observable acceptance criteria.

- Use a clean-room approach. Work from public behavior and published formats. Keep borrowed assets, proprietary software, guest images, keys and personal inventories out of Git.
- Check [the Craft dependency map](docs/CRAFT-LIBS.md) before adding new UI, protocol or format implementations. Keep the workspace pins coherent. Put operations in the engine so the desktop and CLI agree. Keep UI dependencies out of the model, host, I/O, engine and CLI.
- Never infer a working hypervisor from the OS alone. Preserve manual setup on unknown media. Never launch, mount, extract or install as a side effect of inspecting input.
- Keep hardware tests opt-in. Use synthetic fixtures in normal tests. Validate malformed input, interrupted writes and recovery. Preserve existing VM data on failure.
- Run `cargo fmt --all --check`, `cargo xtask layers`, `cargo xtask parity`, `cargo test --locked --workspace` and `cargo clippy --locked --workspace --all-targets -- -D warnings`. For UI changes also run the desktop and inspect first launch, keyboard focus, errors and populated states.
- Keep the README and linked screenshots current with visible UI and guest workflow changes. Follow [the screenshot guide](docs/SCREENSHOTS.md), review the real captures, and include affected images and captions in the same change. Avoid unrelated screenshot churn.
