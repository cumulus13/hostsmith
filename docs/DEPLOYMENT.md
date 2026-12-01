# Deployment

The server must run with enough rights to write the hosts file: **root** on Linux / macOS and **Administrator / SYSTEM** on Windows. Because that is a powerful position, keep the default bind address (`127.0.0.1`) unless you really need remote access, and put TLS in front of it when you do (see [SECURITY.md](SECURITY.md)).

## Linux (systemd)

```ini
# /etc/systemd/system/hostsmithd.service
[Unit]
Description=Hostsmith hosts file manager
After=network.target

[Service]
ExecStart=/usr/local/bin/hostsmithd --data-dir /var/lib/hostsmith --bind 127.0.0.1:8787
Environment=RUST_LOG=info
Restart=on-failure
NoNewPrivileges=true
PrivateTmp=true
ProtectHome=true
StateDirectory=hostsmith

[Install]
WantedBy=multi-user.target
```

```bash
sudo install -m 0755 hostsmithd hostsmith /usr/local/bin/
sudo systemctl daemon-reload && sudo systemctl enable --now hostsmithd
sudo journalctl -u hostsmithd | grep -A4 "First start"      # initial admin password
```

## macOS (launchd)

```xml
<!-- /Library/LaunchDaemons/com.cumulus13.hostsmith.plist -->
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>com.cumulus13.hostsmith</string>
  <key>ProgramArguments</key><array>
    <string>/usr/local/bin/hostsmithd</string>
    <string>--data-dir</string><string>/usr/local/var/hostsmith</string>
  </array>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
  <key>StandardErrorPath</key><string>/var/log/hostsmithd.log</string>
</dict></plist>
```

```bash
sudo launchctl bootstrap system /Library/LaunchDaemons/com.cumulus13.hostsmith.plist
```

## Windows

Run as a scheduled task under `SYSTEM` (elevated PowerShell):

```powershell
New-Item -ItemType Directory C:\ProgramData\Hostsmith -Force | Out-Null
schtasks /Create /TN Hostsmith /SC ONSTART /RU SYSTEM /RL HIGHEST `
  /TR "\"C:\Program Files\Hostsmith\hostsmithd.exe\" --data-dir C:\ProgramData\Hostsmith"
schtasks /Run /TN Hostsmith
```

The first-start admin password is only printed to the console; to know it in advance set `HOSTSMITH_ADMIN_PASSWORD` for the first start, or afterwards run `hostsmithd.exe user passwd admin --data-dir C:\ProgramData\Hostsmith`.

Windows Defender may monitor the hosts file; if it blocks edits, add an exclusion for the Hostsmith process or the file.

## Reverse proxy with TLS

Keep `hostsmithd` on loopback and terminate TLS in the proxy. Start the server with `--secure-cookies`.

Caddy:

```
hosts.example.net {
    reverse_proxy 127.0.0.1:8787
}
```

nginx:

```nginx
server {
    listen 443 ssl;
    server_name hosts.example.net;
    # ssl_certificate / ssl_certificate_key ...
    client_max_body_size 5m;
    location / {
        proxy_pass http://127.0.0.1:8787;
        proxy_set_header Host $host;
        proxy_set_header X-Forwarded-For $remote_addr;
    }
}
```

Login throttling is keyed by username and the peer address, so behind a proxy all clients share the proxy's address. Restrict access further at the proxy (IP allow-list, mTLS, SSO) if the service is reachable from untrusted networks.

## Containers

A container has its own `/etc/hosts`, so Hostsmith there only manages the container's file. To manage the host's file, run the binary on the host, or bind-mount the file (`-v /etc/hosts:/etc/hosts`). Hostsmith writes the file in place (no rename), so bind mounts work.

## Backups and data

* Users, sessions and history live in `<data-dir>/hostsmith.db` (SQLite, WAL mode). Back up the directory while the server is stopped, or use `sqlite3 hostsmith.db ".backup out.db"`.
* The history keeps the newest `--max-history` snapshots (default 500). Each snapshot is a full copy of the file.

## Upgrading

Stop the service, replace the binaries, start it again. The database schema is created and extended automatically.

## Troubleshooting

| Symptom | Cause / fix |
|---------|-------------|
| Banner "hosts file is read-only" | start the server as Administrator / root |
| `permission denied writing ...` (HTTP 500) | same as above, or the file is immutable (`chattr -i /etc/hosts`) |
| `409` on save | the file changed after you loaded it; reload and retry |
| `Flush DNS` reports "no supported DNS cache service" | harmless on Linux without systemd-resolved / nscd; `/etc/hosts` is re-read automatically |
| Forgot the admin password | `hostsmithd user passwd admin --data-dir ...` |

## 👤 Author
        
[Hadi Cahyadi](mailto:cumulus13@gmail.com)
    

[![Buy Me a Coffee](https://www.buymeacoffee.com/assets/img/custom_images/orange_img.png)](https://www.buymeacoffee.com/cumulus13)

[![Donate via Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/cumulus13)
 
[Support me on Patreon](https://www.patreon.com/cumulus13)