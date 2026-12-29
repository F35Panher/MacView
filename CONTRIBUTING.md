# Contributing to MacView

Thanks for your interest in improving MacView. Issues and pull requests are welcome.

## Development setup

- Install Rust 1.95 or newer and the Xcode Command Line Tools.
- Build and run with `cargo run --release -- /path/to/image`.
- Keep changes focused and preserve the keyboard-first macOS experience.
- Do not add credentials, signing certificates, provisioning profiles, or generated `target/` output.

## Before opening a pull request

Run the same checks as CI:

```sh
cargo fmt --all -- --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo audit
```

Include tests for behavior changes, update relevant documentation, and describe the user-visible effect and validation in your pull request. Do not ignore RustSec advisories without documenting the rationale and affected dependency path.

Contributions are submitted under the Apache-2.0 license; see [LICENSE](LICENSE).
