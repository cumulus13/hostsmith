# Contributing

1. Fork, create a branch, make your change.
2. Run the checks that CI runs:
   ```bash
   cargo fmt --all --check
   cargo clippy --workspace --all-targets --locked -- -D warnings
   cargo test --workspace --locked
   ```
3. Add tests for behaviour changes (`crates/hostsmith-core` for parsing, `crates/hostsmith-server/tests/api.rs` for API behaviour).
4. Update `CHANGELOG.md` and the relevant file in `docs/`.
5. Open a pull request.

**Never develop against your real hosts file.** Use `--hosts-file ./scratch-hosts`.

## GitHub Actions policy

* Use current action majors (`actions/checkout@v7`, `actions/upload-artifact@v7` with `actions/download-artifact@v8`, `softprops/action-gh-release@v3`, `Swatinem/rust-cache@v2`). Dependabot opens weekly update PRs.
* Before changing a runner label, check the [runner list](https://docs.github.com/en/actions/reference/runners/github-hosted-runners) and the `actions/runner-images` deprecation notices. `macos-13` (retired December 2025) and `macos-14` (retired 2026-11-02) must not be used; use `macos-15` (arm64) and `macos-15-intel` (x86_64, supported until fall 2027).
