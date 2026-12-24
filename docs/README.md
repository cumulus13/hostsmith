# Hostsmith

A cross-platform manager for your **hosts file** (`C:\Windows\System32\drivers\etc\hosts`, `/etc/hosts`, ...), written in Rust.

* **Web UI** (dark / light) - add, edit, enable/disable and delete entries, raw editor, import / export
* **History** - every change is a snapshot with a unified diff and one-click restore; edits made *outside* Hostsmith are detected and recorded too
* **REST API** - everything the UI does, token authenticated, with optimistic concurrency
* **CLI client** (`hostsmith`) - the same features as the web app, scriptable
* **Users & roles** - `viewer`, `editor`, `admin`; argon2id password hashes, API tokens, login throttling
* **Safe by design** - unknown lines and comments are preserved byte for byte, validation of IPs and hostnames, duplicate-hostname warnings, CRLF/LF style kept
* **Extras** - DNS cache flush (Windows / macOS / Linux), search and filters, conflict detection (`If-Match`), single static binary with the UI embedded

| Component | Binary | Crate |
|-----------|--------|-------|
| Server (web UI + API) | `hostsmithd` | `hostsmith-server` |
| CLI client | `hostsmith` | `hostsmith-cli` |
| Hosts parser, shared API types | - | `hostsmith-core` |

## Quick start

### Install

Download an archive from the [Releases](https://github.com/cumulus13/hostsmith/releases) page (Linux x64 / arm64 / musl, Windows x64 / arm64, macOS arm64 / Intel), or build from source:

```bash
cargo install --path crates/hostsmith-server   # hostsmithd
cargo install --path crates/hostsmith-cli      # hostsmith
```

### Run the server

Editing the hosts file requires elevated rights, so start the server as **Administrator** (Windows) or **root** (Linux / macOS):

```bash
sudo hostsmithd --data-dir /var/lib/hostsmith        # Linux / macOS
```
```powershell
hostsmithd.exe --data-dir C:\ProgramData\Hostsmith   # elevated PowerShell
```

On first start an `admin` account is created and its random password is printed once in the console. (Set `HOSTSMITH_ADMIN_PASSWORD` to choose it yourself.) Open <http://127.0.0.1:8787/> and sign in.

Without elevated rights the server still starts, shows the file and history, and tells you that it is read-only.

### Use the CLI

```bash
hostsmith login --server http://127.0.0.1:8787 -u admin     # saves an API token
hostsmith add 10.0.0.5 app.test www.app.test -c "staging"
hostsmith list
hostsmith disable app.test
hostsmith history
hostsmith diff 7
hostsmith restore 5
hostsmith flush-dns
```

See [docs/CLI.md](docs/CLI.md) for every command.

### Use the API

```bash
TOKEN=$(hostsmith tokens create my-script)          # or create one on the Account page
curl -H "Authorization: Bearer $TOKEN" http://127.0.0.1:8787/api/v1/entries
```

See [docs/API.md](docs/API.md).

## Configuration

Every option is a flag **and** an environment variable.

| Flag | Environment variable | Default | Description |
|------|----------------------|---------|-------------|
| `--hosts-file` | `HOSTSMITH_HOSTS_FILE` | platform default | File to manage |
| `--data-dir` | `HOSTSMITH_DATA_DIR` | `./hostsmith-data` | SQLite database (users, sessions, history) |
| `--bind` | `HOSTSMITH_BIND` | `127.0.0.1:8787` | Listen address |
| `--session-hours` | `HOSTSMITH_SESSION_HOURS` | `24` | Web session lifetime |
| `--secure-cookies` | `HOSTSMITH_SECURE_COOKIES` | off | Mark the session cookie `Secure` (use behind HTTPS) |
| `--max-history` | `HOSTSMITH_MAX_HISTORY` | `500` | Snapshots to keep |
| - | `HOSTSMITH_ADMIN_PASSWORD` | random | Password for the first `admin` account |
| - | `RUST_LOG` | `info` | Log level |

Default hosts file: Windows `%SystemRoot%\System32\drivers\etc\hosts`, Linux / macOS `/etc/hosts`, Termux `$PREFIX/etc/hosts`.

Manage users without a running server:

```bash
hostsmithd user list
hostsmithd user add alice --role editor
hostsmithd user passwd admin          # forgot the admin password
```

## How entries are interpreted

* `127.0.0.1 app.test www.app.test # note` - an enabled entry with two hostnames and a comment
* `# 127.0.0.1 app.test` - a **disabled** entry (a commented-out line that looks like an entry). Pure comments are never touched
* Anything else (blank lines, headers, malformed lines) is kept verbatim and visible in the raw editor
* The *line number* identifies an entry; clients send the file revision in `If-Match`, so a stale edit is rejected with `409` instead of overwriting newer changes

## Documentation

* [API reference](docs/API.md)
* [CLI reference](docs/CLI.md)
* [Deployment](docs/DEPLOYMENT.md) - systemd, launchd, Windows, reverse proxy / TLS
* [Security](docs/SECURITY.md)
* [Architecture](docs/ARCHITECTURE.md)
* [Contributing](CONTRIBUTING.md) and [Changelog](CHANGELOG.md)

## Development

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo run -p hostsmith-server -- --hosts-file ./sample-hosts --data-dir ./dev-data
```

Use `--hosts-file` with a scratch file while developing so that you never touch the real one.

## License

MIT - see [LICENSE](LICENSE).

## 👤 Author
        
[Hadi Cahyadi](mailto:cumulus13@gmail.com)
    

[![Buy Me a Coffee](https://www.buymeacoffee.com/assets/img/custom_images/orange_img.png)](https://www.buymeacoffee.com/cumulus13)

[![Donate via Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/cumulus13)
 
[Support me on Patreon](https://www.patreon.com/cumulus13)