# CLI reference

`hostsmith` talks to a running `hostsmithd` over the REST API, so it works the same on every platform and also against a remote server. It does **not** need elevated rights.

## Global options

| Option | Environment | Description |
|--------|-------------|-------------|
| `-s, --server URL` | `HOSTSMITH_SERVER` | server address (default: saved by `login`, else `http://127.0.0.1:8787`) |
| `--token TOKEN` | `HOSTSMITH_TOKEN` | API token (default: saved by `login`) |
| `--insecure` | `HOSTSMITH_INSECURE` | accept self-signed TLS certificates |
| `--json` | - | JSON output for `list`, `status`, `history`, `diff`, `users list`, `tokens list`, `whoami` |

`login` stores `{server, token}` in `~/.config/hostsmith/cli.json` (Linux), `~/Library/Application Support/hostsmith/cli.json` (macOS) or `%APPDATA%\hostsmith\cli.json` (Windows). On Unix the file is `0600`.

## Commands

| Command | Description |
|---------|-------------|
| `login [-u USER] [--password PW]` | sign in, create and save a 90 day token (password is prompted if omitted) |
| `logout` | revoke the token and forget it |
| `whoami` | show the signed-in user |
| `status` | server version, hosts path, writable?, entries, revision |
| `list [-q TEXT] [--enabled \| --disabled]` (`ls`) | show entries |
| `add IP HOST... [-c COMMENT] [--disabled]` | add an entry |
| `edit TARGET [--ip IP] [--hostnames H...] [-c COMMENT \| --no-comment]` | change an entry |
| `remove TARGET` (`rm`, `delete`) | delete an entry |
| `enable TARGET` / `disable TARGET` | uncomment / comment out an entry |
| `show` | print the raw file |
| `export [-o FILE]` | write the file to disk or stdout |
| `import FILE [--replace]` | merge entries (default) or replace the file; `-` reads stdin |
| `history [-n N]` | recent snapshots |
| `diff ID [--against previous\|current\|ID]` | colored unified diff |
| `restore ID [-y]` | restore a snapshot (asks first unless `-y`) |
| `flush-dns` | flush the server machine's DNS cache |
| `passwd` | change your own password |
| `users list \| add USER [--role R] \| remove USER \| role USER ROLE \| passwd USER` | user management (admin) |
| `tokens list \| create NAME [--days N] \| revoke ID` | API tokens |

**TARGET** is a line number (`list` shows them) or a hostname. If a hostname matches several entries the command stops and lists the line numbers.

Every change command fetches the current revision first and sends it as `If-Match`, so a concurrent edit makes the command fail with a conflict instead of overwriting anything.

## Examples

```bash
hostsmith login -s https://hosts.example.net -u alice
hostsmith add 127.0.0.1 blocked.example --disabled
hostsmith enable blocked.example
hostsmith list -q example
hostsmith export -o backup-hosts.txt
curl -s https://example.com/dev-hosts.txt | hostsmith import -        # merge entries
hostsmith history -n 5 && hostsmith diff 42 --against current
HOSTSMITH_TOKEN=$(hostsmith tokens create ci --days 30) hostsmith status
```

Exit status is `0` on success and `1` on any error (message on stderr).

## 👤 Author
        
[Hadi Cahyadi](mailto:cumulus13@gmail.com)
    

[![Buy Me a Coffee](https://www.buymeacoffee.com/assets/img/custom_images/orange_img.png)](https://www.buymeacoffee.com/cumulus13)

[![Donate via Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/cumulus13)
 
[Support me on Patreon](https://www.patreon.com/cumulus13)