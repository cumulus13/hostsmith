//! Platform specific helpers: hosts file location, I/O and DNS cache flushing.

use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::Command;

/// Default location of the hosts file on the current platform.
pub fn default_hosts_path() -> PathBuf {
    #[cfg(windows)]
    {
        let root = std::env::var_os("SystemRoot")
            .or_else(|| std::env::var_os("windir"))
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        root.join("System32")
            .join("drivers")
            .join("etc")
            .join("hosts")
    }
    #[cfg(not(windows))]
    {
        // Termux (Android) keeps the file below $PREFIX.
        if let Some(prefix) = std::env::var_os("PREFIX") {
            let p = PathBuf::from(prefix);
            if p.to_string_lossy().contains("com.termux") {
                return p.join("etc").join("hosts");
            }
        }
        PathBuf::from("/etc/hosts")
    }
}

pub fn os_name() -> &'static str {
    std::env::consts::OS
}

/// Read the hosts file. Invalid UTF-8 (legacy ANSI comments on Windows) is
/// replaced instead of failing.
pub fn read_hosts(path: &std::path::Path) -> io::Result<String> {
    let bytes = std::fs::read(path)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Write the hosts file in place. The file is *not* replaced via rename so
/// that ACLs, ownership and bind mounts (containers) keep working.
pub fn write_hosts(path: &std::path::Path, content: &str) -> io::Result<()> {
    let mut f = OpenOptions::new()
        .write(true)
        .truncate(true)
        .create(true)
        .open(path)
        .map_err(|e| {
            if e.kind() == io::ErrorKind::PermissionDenied {
                io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    format!(
                        "permission denied writing {} - run the server as Administrator (Windows) or root (Linux/macOS)",
                        path.display()
                    ),
                )
            } else {
                e
            }
        })?;
    f.write_all(content.as_bytes())?;
    f.flush()?;
    f.sync_all()
}

/// Whether the current process is allowed to modify the hosts file.
pub fn is_writable(path: &std::path::Path) -> bool {
    OpenOptions::new().append(true).open(path).is_ok()
}

/// Flush the operating system DNS cache (best effort).
pub fn flush_dns() -> Result<String, String> {
    fn run(cmd: &str, args: &[&str]) -> Result<(), String> {
        match Command::new(cmd).args(args).output() {
            Ok(o) if o.status.success() => Ok(()),
            Ok(o) => Err(format!(
                "`{cmd}` failed: {}",
                String::from_utf8_lossy(&o.stderr).trim()
            )),
            Err(e) => Err(format!("`{cmd}`: {e}")),
        }
    }

    #[cfg(windows)]
    {
        run("ipconfig", &["/flushdns"])
            .map(|_| "DNS resolver cache flushed (ipconfig /flushdns)".into())
    }
    #[cfg(target_os = "macos")]
    {
        run("dscacheutil", &["-flushcache"])?;
        run("killall", &["-HUP", "mDNSResponder"])
            .map(|_| "DNS cache flushed (dscacheutil + mDNSResponder)".into())
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        let attempts: [(&str, &[&str]); 4] = [
            ("resolvectl", &["flush-caches"]),
            ("systemd-resolve", &["--flush-caches"]),
            ("nscd", &["-i", "hosts"]),
            ("rc-service", &["nscd", "restart"]),
        ];
        let mut errors = Vec::new();
        for (cmd, args) in attempts {
            match run(cmd, args) {
                Ok(()) => return Ok(format!("DNS cache flushed ({cmd})")),
                Err(e) => errors.push(e),
            }
        }
        Err(format!(
            "no supported DNS cache service found (usually harmless - /etc/hosts is re-read automatically): {}",
            errors.join("; ")
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_path_looks_right() {
        let p = default_hosts_path();
        assert!(p.ends_with("hosts"));
    }

    #[test]
    fn write_and_read_roundtrip() {
        let dir = std::env::temp_dir().join(format!("hostsmith-core-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("hosts");
        write_hosts(&f, "127.0.0.1 a\n").unwrap();
        assert_eq!(read_hosts(&f).unwrap(), "127.0.0.1 a\n");
        assert!(is_writable(&f));
        write_hosts(&f, "x\n").unwrap();
        assert_eq!(read_hosts(&f).unwrap(), "x\n");
        std::fs::remove_dir_all(&dir).ok();
    }
}
