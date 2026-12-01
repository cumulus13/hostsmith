# Architecture

```
            +-------------------+          HTTP/JSON          +--------------------+
 browser -> |  embedded web UI  | <-------------------------> |                    |
            +-------------------+                             |    hostsmithd      |
 hostsmith (CLI) ---------------------- Bearer token -------> |  actix-web server  |
 scripts / curl ----------------------------------------->   |                    |
                                                              +---------+----------+
                                                                        |
                                           +----------------------------+------------------+
                                           |                                               |
                                  hosts file (in-place write)                    SQLite (users, sessions, history)
```

## Workspace

| Crate | Purpose |
|-------|---------|
| `hostsmith-core` | `HostsFile` parser / editor, platform helpers (paths, read / write, DNS flush), API DTOs shared by server and CLI |
| `hostsmith-server` | actix-web application: auth, REST API, history, embedded UI (`src/static`) |
| `hostsmith-cli` | blocking `reqwest` client with `clap` commands |

## The hosts file model (`hostsmith-core`)

`HostsFile` is a list of `Line`s:

* `Line::Text(raw)` - blank lines, comments and anything unparsable, stored verbatim
* `Line::Entry` - `ip`, `hostnames`, optional inline `comment`, `enabled`, and the `raw` original text

A line `# 1.2.3.4 host` is parsed as a **disabled** entry when the remainder is a valid IP followed by valid hostnames. `raw` is dropped when an entry is modified, so untouched lines are written back byte for byte and diffs contain only real changes. The detected line ending (CRLF / LF) is preserved. New entries are inserted after the last non-blank line.

Entries are addressed by their 1-based line number. Because numbers shift after inserts and deletes, mutating calls accept `If-Match: <revision>` where the revision is the first 8 bytes of the SHA-256 of the file content.

## A change, step by step (`AppState::apply`)

1. take the file lock
2. read the current file, compute its revision
3. if the newest history snapshot differs, record an `external` snapshot (or `baseline` on first run)
4. compare `If-Match` with the revision -> `409` on mismatch
5. run the change on the parsed file and render it
6. if the content is unchanged, return without a snapshot
7. write the file in place (truncate + write + fsync), then store a history snapshot and prune old ones

History is also synchronized whenever it is listed, so out-of-band edits show up without needing a change first.

## Authentication

`AuthUser` is an actix extractor. It reads `Authorization: Bearer` or the session cookie, hashes the token with SHA-256, joins `sessions` with `users` and checks expiry. Cookie requests that are not GET / HEAD / OPTIONS must carry `X-Requested-With: hostsmith`. Password hashing runs on the blocking thread pool.

## Database

SQLite (bundled, WAL):

* `users(id, username, password_hash, role, created_at)`
* `sessions(id, user_id, token_hash, kind, name, created_at, expires_at, last_used_at)` - `kind` is `session` (web) or `token` (API)
* `history(id, created_at, actor, action, summary, revision, content)`

## Web UI

A dependency-free single page app (`app.js`, `app.css`, `index.html`) compiled into the binary with `include_str!`. Hash routing (`#/entries`, `#/raw`, `#/history`, `#/users`, `#/account`), theme saved in `localStorage` and defaulting to the OS preference. No inline scripts or styles, which keeps the CSP strict.

## Tests

* `hostsmith-core`: parser round trip, edits, CRLF, validation, conflicts, merge
* `hostsmith-server`: password / token helpers and an integration suite (`tests/api.rs`) that drives the whole API with temporary files: auth, roles, throttling, CSRF, entry lifecycle, `If-Match`, history, diff, restore, import / export, external change detection
* `hostsmith-cli`: target resolution and URL encoding

## 👤 Author
        
[Hadi Cahyadi](mailto:cumulus13@gmail.com)
    

[![Buy Me a Coffee](https://www.buymeacoffee.com/assets/img/custom_images/orange_img.png)](https://www.buymeacoffee.com/cumulus13)

[![Donate via Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/cumulus13)
 
[Support me on Patreon](https://www.patreon.com/cumulus13)