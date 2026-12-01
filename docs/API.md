# REST API

Base path: `/api/v1`. All bodies are JSON (`Content-Type: application/json`) unless noted.

## Authentication

Send a token with every request:

```
Authorization: Bearer hsm_...
```

Get a token by signing in with `token_name` (the CLI does this) or by creating one on the **Account** page / `POST /tokens`:

```bash
curl -s -X POST http://127.0.0.1:8787/api/v1/auth/login \
  -H 'Content-Type: application/json' \
  -d '{"username":"admin","password":"...","token_name":"my-script"}'
# {"token":"hsm_...","expires_at":"2027-03-01T10:00:00Z","user":{...}}
```

* Tokens obtained by login expire after 90 days; tokens from `POST /tokens` never expire unless `expires_in_days` is set.
* The web UI uses an `HttpOnly`, `SameSite=Strict` cookie instead. Cookie-authenticated requests that change state must also send `X-Requested-With: hostsmith` (CSRF protection). Bearer-token requests do not need it.
* After 5 failed logins for the same username and IP the server answers `429` for 10 minutes.

## Roles

| Role | Can |
|------|-----|
| `viewer` | read entries, raw file, history, export |
| `editor` | + change entries, import, restore, flush DNS |
| `admin` | + manage users |

## Errors

Non-2xx responses carry `{"error": "message"}`.

| Status | Meaning |
|--------|---------|
| 400 | validation error (bad IP, hostname, JSON) |
| 401 | missing / invalid / expired credentials |
| 403 | role too low, or missing CSRF header |
| 404 | unknown entry / snapshot / user |
| 409 | revision conflict (`If-Match`), duplicate user, last-admin protection |
| 429 | too many failed logins |
| 500 | server error, e.g. the hosts file is not writable |

## Concurrency (`If-Match`)

`GET /entries` and `GET /raw` return a `revision`. Send it back as `If-Match: <revision>` on a change; if the file changed in between, the server answers `409` and does nothing. Omitting the header skips the check.

## Endpoints

### Session

| Method & path | Role | Description |
|---------------|------|-------------|
| `GET /health` | none | `{"status":"ok","version":"..."}` |
| `POST /auth/login` | none | `{username,password,token_name?}` -> `{token,expires_at,user}` |
| `POST /auth/logout` | any | revoke the current session / token |
| `GET /auth/me` | any | current user |
| `POST /auth/password` | any | `{current_password,new_password}`; other sessions are revoked |
| `GET /status` | any | version, hosts path, OS, writable?, entry count, revision |

### Entries

An entry: `{"line":3,"ip":"10.0.0.5","hostnames":["app.test"],"comment":"x","enabled":true}`. `line` is the 1-based line number in the file.

| Method & path | Role | Description |
|---------------|------|-------------|
| `GET /entries?q=&enabled=` | any | `{revision,path,entries,conflicts}`; `q` matches IP / hostname / comment |
| `POST /entries` | editor | body `{ip,hostnames[],comment?,enabled?}` -> `201 {revision,entry,history_id}` |
| `PUT /entries/{line}` | editor | replace an entry (same body) |
| `PUT /entries/{line}/enabled` | editor | `{"enabled":false}` comments the entry out |
| `DELETE /entries/{line}` | editor | remove the entry |

`conflicts` lists hostnames that are defined on more than one enabled line.

### Raw file, import, export

| Method & path | Role | Description |
|---------------|------|-------------|
| `GET /raw` | any | `{revision,content}` |
| `PUT /raw` | editor | `{content}` replaces the file (line endings follow the current file) |
| `GET /export` | any | the file as `text/plain` download |
| `POST /import` | editor | `{content, mode:"merge"|"replace"}` -> `{revision,added,history_id}` |

### History

| Method & path | Role | Description |
|---------------|------|-------------|
| `GET /history?limit=&offset=` | any | newest first: `[{id,created_at,actor,action,summary,size}]` |
| `GET /history/{id}` | any | `{item,content}` |
| `GET /history/{id}/diff?against=` | any | unified diff; `against` = `previous` (default), `current` or a snapshot id |
| `POST /history/{id}/restore` | editor | write that snapshot back (recorded as a new snapshot) |

Actions: `baseline`, `external` (changed outside Hostsmith), `add`, `update`, `toggle`, `delete`, `raw-edit`, `import`, `restore`.

### System

| Method & path | Role | Description |
|---------------|------|-------------|
| `POST /flush-dns` | editor | flush the OS resolver cache -> `{ok,message}` |

### Users and tokens

| Method & path | Role | Description |
|---------------|------|-------------|
| `GET /users` | admin | list users |
| `POST /users` | admin | `{username,password,role}` |
| `PATCH /users/{id}` | admin | `{role?,password?}`; a password change revokes that user's sessions |
| `DELETE /users/{id}` | admin | not yourself, not the last admin |
| `GET /tokens` | any | your tokens and sessions |
| `POST /tokens` | any | `{name,expires_in_days?}` -> `{token,info}` (token shown once) |
| `DELETE /tokens/{id}` | any | revoke |

## Example session

```bash
API=http://127.0.0.1:8787/api/v1
H="Authorization: Bearer $TOKEN"

REV=$(curl -s -H "$H" $API/entries | jq -r .revision)

curl -s -X POST $API/entries -H "$H" -H "If-Match: $REV" -H 'Content-Type: application/json' \
  -d '{"ip":"10.0.0.5","hostnames":["app.test","www.app.test"],"comment":"staging"}'

curl -s -H "$H" "$API/history?limit=3"
curl -s -H "$H" "$API/history/12/diff"
```

## 👤 Author
        
[Hadi Cahyadi](mailto:cumulus13@gmail.com)
    

[![Buy Me a Coffee](https://www.buymeacoffee.com/assets/img/custom_images/orange_img.png)](https://www.buymeacoffee.com/cumulus13)

[![Donate via Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/cumulus13)
 
[Support me on Patreon](https://www.patreon.com/cumulus13)