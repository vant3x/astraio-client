# Contributing to Astraio Client

Install [stable Rust](https://rustup.rs/) and Git. On Debian or Ubuntu, install the native dependencies used by CI.

```sh
sudo apt install libxkbcommon-dev libwayland-dev libxrandr-dev libxcursor-dev libxi6 libxinerama-dev libglib2.0-dev libgtk-3-dev libxdo-dev
```

```sh
git clone https://github.com/vant3x/astranova-client-rust.git
cd astranova-client-rust
cargo run --locked
```

## Pull requests

Run the following checks from the client checkout.

```sh
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Describe the behavior change and how you verified it. Include screenshots for visible UI changes and update [CHANGELOG.md](CHANGELOG.md) for user-facing changes. Update the [web documentation](https://github.com/vant3x/Astranovaclient-web/tree/main/content) when a workflow changes.

Read the [architecture guide](https://astraio.vercel.app/docs/contributors/architecture) for the boundaries between Iced, the CLI, request execution, and persistence.

## Reporting issues

Include the Astraio version, operating system, and steps to reproduce. Remove credentials and private request data from examples and screenshots. Report security issues privately to the maintainer at `alejandrovelasquezmol@gmail.com`. [GitHub Issues](https://github.com/vant3x/astranova-client-rust/issues)

Contributions are licensed under the [MIT License](LICENSE).
