# Changelog

## 0.1.0 - 2026-12-01

Initial release.

- Server `hostsmithd` (Rust, actix-web) with embedded dark/light web UI
- Lossless hosts file parser: comments, blank lines and untouched entries are preserved byte for byte; CRLF/LF style is kept
- Add / edit / delete / enable / disable entries, raw editor, import (merge / replace) and export
- Change history with unified diffs and one-click restore; changes made outside Hostsmith are detected and recorded
- Users with roles (viewer, editor, admin), argon2id password hashes, API tokens, login throttling
- REST API under `/api/v1` with optimistic concurrency (`If-Match`)
- CLI client `hostsmith` with the same features as the web UI
- DNS cache flush for Windows, macOS and Linux
- GitHub Actions CI and release workflows (Linux x64/arm64/musl, Windows x64/arm64, macOS arm64/Intel)
