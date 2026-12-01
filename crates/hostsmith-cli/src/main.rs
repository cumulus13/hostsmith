//! File: crates\hostsmith-cli\src\main.rs
//! Author: Hadi Cahyadi <cumulus13@gmail.com>
//! Date: 2026-12-01
//! Description: 
//! License: MIT

mod client;

use std::io::{IsTerminal, Read, Write};
use std::path::PathBuf;

use anyhow::{anyhow, bail, Context, Result};
use clap::{Parser, Subcommand};
use clap_color_help::default_styles;
use clap_version_flag::colorful_version;
use client::{Client, SavedConfig};
use hostsmith_core::api::*;
use reqwest::Method;
use serde_json::json;

/// Command line client for a Hostsmith server.
#[derive(Parser)]
#[command(name = "hostsmith", version, about, propagate_version = true, styles=default_styles())]
struct Cli {
    /// Server URL (default: saved by `login`, else http://127.0.0.1:8787).
    #[arg(long, short = 's', env = "HOSTSMITH_SERVER", global = true)]
    server: Option<String>,

    /// API token (default: saved by `login`).
    #[arg(long, env = "HOSTSMITH_TOKEN", global = true, hide_env_values = true)]
    token: Option<String>,

    /// Accept invalid / self-signed TLS certificates.
    #[arg(long, env = "HOSTSMITH_INSECURE", global = true)]
    insecure: bool,

    /// Print JSON instead of tables where supported.
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Sign in and save an API token.
    Login {
        #[arg(long, short = 'u')]
        username: Option<String>,
        /// Password (prompted when omitted).
        #[arg(long, env = "HOSTSMITH_PASSWORD", hide_env_values = true)]
        password: Option<String>,
    },
    /// Revoke the saved token and forget it.
    Logout,
    /// Show the signed-in user.
    Whoami,
    /// Show server status.
    Status,
    /// List entries.
    #[command(alias = "ls")]
    List {
        /// Filter by IP, hostname or comment.
        #[arg(short, long)]
        query: Option<String>,
        #[arg(long, conflicts_with = "disabled")]
        enabled: bool,
        #[arg(long)]
        disabled: bool,
    },
    /// Add an entry: hostsmith add 127.0.0.1 app.test www.app.test
    Add {
        ip: String,
        #[arg(required = true)]
        hostnames: Vec<String>,
        #[arg(short, long)]
        comment: Option<String>,
        /// Add the entry commented out.
        #[arg(long)]
        disabled: bool,
    },
    /// Change an entry. TARGET is a line number or a hostname.
    Edit {
        target: String,
        #[arg(long)]
        ip: Option<String>,
        /// Replace the hostnames (space separated).
        #[arg(long, num_args = 1.., value_name = "HOST")]
        hostnames: Option<Vec<String>>,
        #[arg(short, long, conflicts_with = "no_comment")]
        comment: Option<String>,
        #[arg(long)]
        no_comment: bool,
    },
    /// Delete an entry (line number or hostname).
    #[command(alias = "rm", alias = "delete")]
    Remove { target: String },
    /// Enable (uncomment) an entry.
    Enable { target: String },
    /// Disable (comment out) an entry.
    Disable { target: String },
    /// Print the raw hosts file.
    Show,
    /// Export the hosts file to a file (or stdout).
    Export {
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Import a hosts file ("-" reads stdin).
    Import {
        file: String,
        /// Replace the whole file instead of merging.
        #[arg(long)]
        replace: bool,
    },
    /// Show the change history.
    History {
        #[arg(short = 'n', long, default_value_t = 20)]
        limit: i64,
    },
    /// Show what a history snapshot changed.
    Diff {
        id: i64,
        /// previous (default), current or a snapshot id.
        #[arg(long, default_value = "previous")]
        against: String,
    },
    /// Restore the hosts file to a history snapshot.
    Restore {
        id: i64,
        /// Do not ask for confirmation.
        #[arg(short, long)]
        yes: bool,
    },
    /// Flush the server's operating system DNS cache.
    FlushDns,
    /// Change your password.
    Passwd,
    /// Manage users (admin).
    #[command(subcommand)]
    Users(UsersCmd),
    /// Manage API tokens.
    #[command(subcommand)]
    Tokens(TokensCmd),
}

#[derive(Subcommand)]
enum UsersCmd {
    List,
    Add {
        username: String,
        #[arg(long, default_value = "editor")]
        role: String,
        #[arg(long, env = "HOSTSMITH_NEW_PASSWORD", hide_env_values = true)]
        password: Option<String>,
    },
    Remove {
        username: String,
    },
    /// Change a user's role (viewer, editor, admin).
    Role {
        username: String,
        role: String,
    },
    /// Set a user's password.
    Passwd {
        username: String,
        #[arg(long, env = "HOSTSMITH_NEW_PASSWORD", hide_env_values = true)]
        password: Option<String>,
    },
}

#[derive(Subcommand)]
enum TokensCmd {
    List,
    Create {
        name: String,
        /// Expire after this many days (default: never).
        #[arg(long)]
        days: Option<u32>,
    },
    Revoke {
        id: i64,
    },
}

// ----------------------------------------------------------------- main --

fn main() {
    if let Err(e) = run() {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

struct Ctx {
    client: Client,
    json: bool,
}

fn run() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 2 && (args[1] == "-V" || args[1] == "--version") {
        let version = colorful_version!();
        version.print_and_exit();
    }
    let cli = Cli::parse();
    let saved = SavedConfig::load();
    let server = cli
        .server
        .clone()
        .or_else(|| saved.server.clone())
        .unwrap_or_else(|| "http://127.0.0.1:8787".to_string());
    let token = cli.token.clone().or_else(|| saved.token.clone());
    let ctx = Ctx {
        client: Client::new(&server, token, cli.insecure)?,
        json: cli.json,
    };

    match cli.command {
        Cmd::Login { username, password } => login(&ctx, username, password),
        Cmd::Logout => logout(&ctx),
        Cmd::Whoami => {
            let me: UserView = ctx.client.get("/auth/me")?;
            if ctx.json {
                println!("{}", serde_json::to_string_pretty(&me)?);
            } else {
                println!("{} ({}) on {}", me.username, me.role, ctx.client.base());
            }
            Ok(())
        }
        Cmd::Status => status(&ctx),
        Cmd::List {
            query,
            enabled,
            disabled,
        } => list(&ctx, query, enabled, disabled),
        Cmd::Add {
            ip,
            hostnames,
            comment,
            disabled,
        } => {
            let (rev, _) = current(&ctx)?;
            let r: ChangeResponse = ctx.client.json(
                Method::POST,
                "/entries",
                Some(json!({ "ip": ip, "hostnames": hostnames, "comment": comment, "enabled": !disabled })),
                Some(&rev),
            )?;
            let e = r.entry.ok_or_else(|| anyhow!("server returned no entry"))?;
            println!("added line {}: {} {}", e.line, e.ip, e.hostnames.join(" "));
            Ok(())
        }
        Cmd::Edit {
            target,
            ip,
            hostnames,
            comment,
            no_comment,
        } => {
            let (rev, entries) = current(&ctx)?;
            let e = resolve(&entries, &target)?;
            let body = json!({
                "ip": ip.unwrap_or_else(|| e.ip.clone()),
                "hostnames": hostnames.unwrap_or_else(|| e.hostnames.clone()),
                "comment": if no_comment { None } else { comment.or_else(|| e.comment.clone()) },
                "enabled": e.enabled,
            });
            let r: ChangeResponse = ctx.client.json(
                Method::PUT,
                &format!("/entries/{}", e.line),
                Some(body),
                Some(&rev),
            )?;
            let n = r.entry.ok_or_else(|| anyhow!("server returned no entry"))?;
            println!(
                "updated line {}: {} {}",
                n.line,
                n.ip,
                n.hostnames.join(" ")
            );
            Ok(())
        }
        Cmd::Remove { target } => {
            let (rev, entries) = current(&ctx)?;
            let e = resolve(&entries, &target)?;
            let _: ChangeResponse = ctx.client.json(
                Method::DELETE,
                &format!("/entries/{}", e.line),
                None,
                Some(&rev),
            )?;
            println!(
                "removed line {}: {} {}",
                e.line,
                e.ip,
                e.hostnames.join(" ")
            );
            Ok(())
        }
        Cmd::Enable { target } => toggle(&ctx, &target, true),
        Cmd::Disable { target } => toggle(&ctx, &target, false),
        Cmd::Show => {
            let r: RawResponse = ctx.client.get("/raw")?;
            print!("{}", r.content);
            Ok(())
        }
        Cmd::Export { output } => {
            let text = ctx.client.text("/export")?;
            match output {
                Some(p) => {
                    std::fs::write(&p, text).with_context(|| format!("writing {}", p.display()))?;
                    println!("exported to {}", p.display());
                }
                None => print!("{text}"),
            }
            Ok(())
        }
        Cmd::Import { file, replace } => {
            let content = if file == "-" {
                let mut s = String::new();
                std::io::stdin().read_to_string(&mut s)?;
                s
            } else {
                std::fs::read_to_string(&file).with_context(|| format!("reading {file}"))?
            };
            let (rev, _) = current(&ctx)?;
            let mode = if replace { "replace" } else { "merge" };
            let r: ImportResponse = ctx.client.json(
                Method::POST,
                "/import",
                Some(json!({ "content": content, "mode": mode })),
                Some(&rev),
            )?;
            if replace {
                println!("hosts file replaced");
            } else {
                println!("{} new entries added", r.added);
            }
            Ok(())
        }
        Cmd::History { limit } => history(&ctx, limit),
        Cmd::Diff { id, against } => {
            let d: DiffResponse = ctx
                .client
                .get(&format!("/history/{id}/diff?against={against}"))?;
            if ctx.json {
                println!("{}", serde_json::to_string_pretty(&d)?);
            } else if d.diff.trim().is_empty() {
                println!("no differences ({} -> {})", d.from, d.to);
            } else {
                print_diff(&d.diff);
            }
            Ok(())
        }
        Cmd::Restore { id, yes } => {
            if !yes && !confirm(&format!("Restore the hosts file to snapshot #{id}?"))? {
                println!("aborted");
                return Ok(());
            }
            let _: ChangeResponse =
                ctx.client
                    .json(Method::POST, &format!("/history/{id}/restore"), None, None)?;
            println!("restored snapshot #{id}");
            Ok(())
        }
        Cmd::FlushDns => {
            let r: FlushResponse = ctx.client.json(Method::POST, "/flush-dns", None, None)?;
            if r.ok {
                println!("{}", r.message);
                Ok(())
            } else {
                bail!("{}", r.message)
            }
        }
        Cmd::Passwd => {
            let current = rpassword::prompt_password("Current password: ")?;
            let new = read_new_password(None)?;
            ctx.client.send(
                Method::POST,
                "/auth/password",
                Some(json!({ "current_password": current, "new_password": new })),
                None,
            )?;
            println!("password changed");
            Ok(())
        }
        Cmd::Users(cmd) => users(&ctx, cmd),
        Cmd::Tokens(cmd) => tokens(&ctx, cmd),
    }
}

// -------------------------------------------------------------- helpers --

fn current(ctx: &Ctx) -> Result<(String, Vec<EntryView>)> {
    let r: EntriesResponse = ctx.client.get("/entries")?;
    Ok((r.revision, r.entries))
}

/// A target is a line number or a hostname.
fn resolve<'a>(entries: &'a [EntryView], target: &str) -> Result<&'a EntryView> {
    if let Ok(line) = target.parse::<usize>() {
        return entries
            .iter()
            .find(|e| e.line == line)
            .ok_or_else(|| anyhow!("no entry on line {line}"));
    }
    let wanted = target.to_ascii_lowercase();
    let hits: Vec<&EntryView> = entries
        .iter()
        .filter(|e| e.hostnames.iter().any(|h| h.to_ascii_lowercase() == wanted))
        .collect();
    match hits.as_slice() {
        [] => bail!("no entry for hostname `{target}`"),
        [one] => Ok(one),
        many => {
            let lines: Vec<String> = many.iter().map(|e| e.line.to_string()).collect();
            bail!(
                "`{target}` matches several entries (lines {}); use a line number",
                lines.join(", ")
            )
        }
    }
}

fn toggle(ctx: &Ctx, target: &str, enabled: bool) -> Result<()> {
    let (rev, entries) = current(ctx)?;
    let e = resolve(&entries, target)?;
    let _: ChangeResponse = ctx.client.json(
        Method::PUT,
        &format!("/entries/{}/enabled", e.line),
        Some(json!({ "enabled": enabled })),
        Some(&rev),
    )?;
    println!(
        "{} line {}: {}",
        if enabled { "enabled" } else { "disabled" },
        e.line,
        e.hostnames.join(" ")
    );
    Ok(())
}

fn confirm(question: &str) -> Result<bool> {
    print!("{question} [y/N] ");
    std::io::stdout().flush()?;
    let mut s = String::new();
    std::io::stdin().read_line(&mut s)?;
    Ok(matches!(
        s.trim().to_ascii_lowercase().as_str(),
        "y" | "yes"
    ))
}

fn read_new_password(given: Option<String>) -> Result<String> {
    if let Some(p) = given {
        return Ok(p);
    }
    let a = rpassword::prompt_password("New password: ")?;
    let b = rpassword::prompt_password("Repeat new password: ")?;
    if a != b {
        bail!("passwords do not match");
    }
    Ok(a)
}

fn use_color() -> bool {
    std::io::stdout().is_terminal()
        && std::env::var_os("NO_COLOR").is_none()
        && (!cfg!(windows)
            || std::env::var_os("WT_SESSION").is_some()
            || std::env::var_os("COLORTERM").is_some())
}

fn print_diff(diff: &str) {
    let color = use_color();
    for line in diff.lines() {
        let code = if !color {
            ""
        } else if line.starts_with("+++") || line.starts_with("---") || line.starts_with("@@") {
            "\x1b[36m"
        } else if line.starts_with('+') {
            "\x1b[32m"
        } else if line.starts_with('-') {
            "\x1b[31m"
        } else {
            ""
        };
        if code.is_empty() {
            println!("{line}");
        } else {
            println!("{code}{line}\x1b[0m");
        }
    }
}

fn print_table(headers: &[&str], rows: &[Vec<String>]) {
    let mut widths: Vec<usize> = headers.iter().map(|h| h.chars().count()).collect();
    for r in rows {
        for (i, c) in r.iter().enumerate() {
            widths[i] = widths[i].max(c.chars().count());
        }
    }
    let line = |cells: Vec<String>| {
        let mut out = String::new();
        for (i, c) in cells.iter().enumerate() {
            if i + 1 == cells.len() {
                out.push_str(c);
            } else {
                out.push_str(&format!("{:<w$}  ", c, w = widths[i]));
            }
        }
        println!("{}", out.trim_end());
    };
    line(headers.iter().map(|s| s.to_string()).collect());
    for r in rows {
        line(r.clone());
    }
}

// ------------------------------------------------------------- commands --

fn login(ctx: &Ctx, username: Option<String>, password: Option<String>) -> Result<()> {
    let username = match username {
        Some(u) => u,
        None => {
            print!("Username: ");
            std::io::stdout().flush()?;
            let mut s = String::new();
            std::io::stdin().read_line(&mut s)?;
            s.trim().to_string()
        }
    };
    let password = match password {
        Some(p) => p,
        None => rpassword::prompt_password("Password: ")?,
    };
    let host = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "unknown".into());
    let r: LoginResponse = ctx.client.json(
        Method::POST,
        "/auth/login",
        Some(json!({ "username": username, "password": password, "token_name": format!("cli@{host}") })),
        None,
    )?;
    SavedConfig {
        server: Some(ctx.client.base().to_string()),
        token: Some(r.token),
    }
    .save()?;
    println!(
        "signed in as {} ({}) - token saved to {}",
        r.user.username,
        r.user.role,
        client::config_path()?.display()
    );
    Ok(())
}

fn logout(ctx: &Ctx) -> Result<()> {
    // Best effort: revoke on the server, then forget the token locally.
    let _ = ctx.client.send(Method::POST, "/auth/logout", None, None);
    let mut saved = SavedConfig::load();
    saved.token = None;
    saved.save()?;
    println!("signed out");
    Ok(())
}

fn status(ctx: &Ctx) -> Result<()> {
    let s: StatusResponse = ctx.client.get("/status")?;
    if ctx.json {
        println!("{}", serde_json::to_string_pretty(&s)?);
        return Ok(());
    }
    println!("server    {}", ctx.client.base());
    println!("version   {}", s.version);
    println!("os        {}", s.os);
    println!("hosts     {}", s.hosts_path);
    println!(
        "writable  {}",
        if s.writable { "yes" } else { "NO (read-only)" }
    );
    println!("entries   {}", s.entries);
    println!("revision  {}", s.revision);
    Ok(())
}

fn list(ctx: &Ctx, query: Option<String>, enabled: bool, disabled: bool) -> Result<()> {
    let mut path = String::from("/entries?");
    if let Some(q) = query {
        path.push_str(&format!("q={}&", urlencode(&q)));
    }
    if enabled {
        path.push_str("enabled=true&");
    }
    if disabled {
        path.push_str("enabled=false&");
    }
    let r: EntriesResponse = ctx.client.get(path.trim_end_matches(['?', '&']))?;
    if ctx.json {
        println!("{}", serde_json::to_string_pretty(&r)?);
        return Ok(());
    }
    if r.entries.is_empty() {
        println!("no entries");
        return Ok(());
    }
    let rows: Vec<Vec<String>> = r
        .entries
        .iter()
        .map(|e| {
            vec![
                e.line.to_string(),
                if e.enabled { "on".into() } else { "off".into() },
                e.ip.clone(),
                e.hostnames.join(" "),
                e.comment.clone().unwrap_or_default(),
            ]
        })
        .collect();
    print_table(&["LINE", "STATE", "IP", "HOSTNAMES", "COMMENT"], &rows);
    for c in &r.conflicts {
        eprintln!(
            "warning: `{}` is defined on several enabled lines: {:?}",
            c.hostname, c.lines
        );
    }
    Ok(())
}

fn history(ctx: &Ctx, limit: i64) -> Result<()> {
    let items: Vec<HistoryItem> = ctx.client.get(&format!("/history?limit={limit}"))?;
    if ctx.json {
        println!("{}", serde_json::to_string_pretty(&items)?);
        return Ok(());
    }
    let rows: Vec<Vec<String>> = items
        .iter()
        .map(|i| {
            vec![
                format!("#{}", i.id),
                i.created_at
                    .replace('T', " ")
                    .trim_end_matches('Z')
                    .to_string(),
                i.actor.clone(),
                i.action.clone(),
                i.summary.clone(),
            ]
        })
        .collect();
    print_table(&["ID", "WHEN (UTC)", "WHO", "ACTION", "SUMMARY"], &rows);
    Ok(())
}

fn users(ctx: &Ctx, cmd: UsersCmd) -> Result<()> {
    let find = |name: &str| -> Result<UserView> {
        let all: Vec<UserView> = ctx.client.get("/users")?;
        all.into_iter()
            .find(|u| u.username.eq_ignore_ascii_case(name))
            .ok_or_else(|| anyhow!("no such user: {name}"))
    };
    match cmd {
        UsersCmd::List => {
            let all: Vec<UserView> = ctx.client.get("/users")?;
            if ctx.json {
                println!("{}", serde_json::to_string_pretty(&all)?);
                return Ok(());
            }
            let rows: Vec<Vec<String>> = all
                .iter()
                .map(|u| {
                    vec![
                        u.id.to_string(),
                        u.username.clone(),
                        u.role.to_string(),
                        u.created_at.clone(),
                    ]
                })
                .collect();
            print_table(&["ID", "USERNAME", "ROLE", "CREATED"], &rows);
        }
        UsersCmd::Add {
            username,
            role,
            password,
        } => {
            let role = Role::parse(&role)
                .ok_or_else(|| anyhow!("role must be viewer, editor or admin"))?;
            let password = read_new_password(password)?;
            let u: UserView = ctx.client.json(
                Method::POST,
                "/users",
                Some(json!({ "username": username, "password": password, "role": role })),
                None,
            )?;
            println!("created {} ({})", u.username, u.role);
        }
        UsersCmd::Remove { username } => {
            let u = find(&username)?;
            ctx.client
                .send(Method::DELETE, &format!("/users/{}", u.id), None, None)?;
            println!("removed {}", u.username);
        }
        UsersCmd::Role { username, role } => {
            let role = Role::parse(&role)
                .ok_or_else(|| anyhow!("role must be viewer, editor or admin"))?;
            let u = find(&username)?;
            ctx.client.send(
                Method::PATCH,
                &format!("/users/{}", u.id),
                Some(json!({ "role": role })),
                None,
            )?;
            println!("{} is now {}", u.username, role);
        }
        UsersCmd::Passwd { username, password } => {
            let u = find(&username)?;
            let password = read_new_password(password)?;
            ctx.client.send(
                Method::PATCH,
                &format!("/users/{}", u.id),
                Some(json!({ "password": password })),
                None,
            )?;
            println!("password updated for {}", u.username);
        }
    }
    Ok(())
}

fn tokens(ctx: &Ctx, cmd: TokensCmd) -> Result<()> {
    match cmd {
        TokensCmd::List => {
            let all: Vec<TokenView> = ctx.client.get("/tokens")?;
            if ctx.json {
                println!("{}", serde_json::to_string_pretty(&all)?);
                return Ok(());
            }
            let rows: Vec<Vec<String>> = all
                .iter()
                .map(|t| {
                    vec![
                        t.id.to_string(),
                        t.name.clone(),
                        t.kind.clone(),
                        t.expires_at.clone().unwrap_or_else(|| "never".into()),
                        t.last_used_at.clone().unwrap_or_else(|| "-".into()),
                    ]
                })
                .collect();
            print_table(&["ID", "NAME", "TYPE", "EXPIRES", "LAST USED"], &rows);
        }
        TokensCmd::Create { name, days } => {
            let r: NewTokenResponse = ctx.client.json(
                Method::POST,
                "/tokens",
                Some(json!({ "name": name, "expires_in_days": days })),
                None,
            )?;
            println!("{}", r.token);
            eprintln!("(shown once - store it safely; use it as HOSTSMITH_TOKEN)");
        }
        TokensCmd::Revoke { id } => {
            ctx.client
                .send(Method::DELETE, &format!("/tokens/{id}"), None, None)?;
            println!("token {id} revoked");
        }
    }
    Ok(())
}

fn urlencode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(line: usize, ip: &str, hosts: &[&str]) -> EntryView {
        EntryView {
            line,
            ip: ip.into(),
            hostnames: hosts.iter().map(|s| s.to_string()).collect(),
            comment: None,
            enabled: true,
        }
    }

    #[test]
    fn resolves_line_and_hostname() {
        let list = vec![
            e(3, "1.1.1.1", &["a.test"]),
            e(4, "2.2.2.2", &["B.test", "c.test"]),
            e(5, "3.3.3.3", &["a.test"]),
        ];
        assert_eq!(resolve(&list, "4").unwrap().ip, "2.2.2.2");
        assert_eq!(resolve(&list, "b.TEST").unwrap().line, 4);
        assert!(resolve(&list, "a.test").is_err()); // ambiguous
        assert!(resolve(&list, "nope.test").is_err());
        assert!(resolve(&list, "99").is_err());
    }

    #[test]
    fn urlencodes() {
        assert_eq!(urlencode("a b&c"), "a%20b%26c");
        assert_eq!(urlencode("dev.test"), "dev.test");
    }
}
