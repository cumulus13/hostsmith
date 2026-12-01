# Security

The hosts file decides where names resolve, so whoever can edit it can redirect traffic (phishing, credential theft). Hostsmith treats this seriously, but you are responsible for how you deploy it.

## What is built in

| Area | Behaviour |
|------|-----------|
| Passwords | argon2id hashes; minimum 8 characters; never logged |
| Sessions | random 256-bit tokens, only the SHA-256 hash is stored; web sessions live in an `HttpOnly`, `SameSite=Strict` cookie (`Secure` with `--secure-cookies`) |
| CSRF | cookie-authenticated state changes require the custom header `X-Requested-With: hostsmith`; Bearer tokens are not ambient credentials |
| Brute force | 5 failed logins per username + address in 10 minutes -> `429`; unknown users are verified against a dummy hash so timing does not reveal accounts |
| Authorization | roles `viewer` < `editor` < `admin`, checked on every endpoint; the last admin cannot be removed or demoted |
| Input | IPs parsed with the Rust standard library, hostnames validated (RFC 1123 labels, `_` allowed), comments must be one line, bodies limited to 4 MiB |
| Output | the web UI builds the DOM with `textContent` only (no `innerHTML`), and a strict Content-Security-Policy (`default-src 'self'`) plus `X-Frame-Options: DENY`, `nosniff`, `no-referrer`, `no-store` are sent |
| Concurrency | writes are serialized and can be guarded with `If-Match`; the file is never replaced by rename, so ACLs and ownership stay intact |
| Audit | every change records who, when, what and a full snapshot; restoring is itself recorded |

## What you must do

1. **Do not expose the server directly.** Default bind is `127.0.0.1`. For remote use, put a TLS reverse proxy in front ([DEPLOYMENT.md](DEPLOYMENT.md)) and add network-level restrictions. The server warns at start-up when bound to a non-loopback address.
2. **Run with the least privilege that still works.** It needs write access to the hosts file only. On Linux you can instead make the file writable for a dedicated group and run the service as that user; flushing DNS may then not be permitted.
3. **Protect the data directory** (`hostsmith.db` holds password hashes and history). On Unix restrict it with `chmod 700`.
4. **Change the initial admin password** and prefer individual accounts with the lowest sufficient role. Use short-lived tokens for automation and revoke tokens you no longer use.
5. **Review the history.** Entries with action `external` mean that something other than Hostsmith changed the file.

## Known limitations

* The login limiter is in memory and per process; restarting the server resets it.
* Sessions and tokens are bearer credentials: anyone holding one acts as that user until it expires or is revoked.
* There is no built-in TLS, 2FA or SSO; use a reverse proxy for those.
* Hostsmith cannot stop other software (malware, other admins) from editing the file; it only records what it notices.

## Reporting a vulnerability

Please open a private security advisory on the GitHub repository (Security tab -> "Report a vulnerability") instead of a public issue.

## 👤 Author
        
[Hadi Cahyadi](mailto:cumulus13@gmail.com)
    

[![Buy Me a Coffee](https://www.buymeacoffee.com/assets/img/custom_images/orange_img.png)](https://www.buymeacoffee.com/cumulus13)

[![Donate via Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/cumulus13)
 
[Support me on Patreon](https://www.patreon.com/cumulus13)