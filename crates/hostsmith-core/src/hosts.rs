//! Lossless parser / editor for hosts files.
//!
//! Every line that Hostsmith does not understand (comments, blank lines,
//! garbage) is preserved verbatim. Entries that were not modified are written
//! back byte-for-byte, so history diffs only show real changes.

use std::collections::BTreeMap;
use std::net::IpAddr;

use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::api::{Conflict, EntryView};

#[derive(Debug, Error, PartialEq, Eq)]
pub enum HostsError {
    #[error("invalid IP address: {0}")]
    InvalidIp(String),
    #[error("invalid hostname: {0}")]
    InvalidHostname(String),
    #[error("at least one hostname is required")]
    NoHostnames,
    #[error("comment must be a single line")]
    BadComment,
    #[error("there is no entry on line {0}")]
    NoSuchEntry(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Eol {
    Lf,
    Crlf,
}

impl Eol {
    fn as_str(self) -> &'static str {
        match self {
            Eol::Lf => "\n",
            Eol::Crlf => "\r\n",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub ip: String,
    pub hostnames: Vec<String>,
    pub comment: Option<String>,
    pub enabled: bool,
    /// Original text; kept until the entry is modified.
    raw: Option<String>,
}

impl Entry {
    /// Validate and build a new entry.
    pub fn new(
        ip: &str,
        hostnames: &[String],
        comment: Option<&str>,
        enabled: bool,
    ) -> Result<Entry, HostsError> {
        let ip = ip.trim();
        if ip.parse::<IpAddr>().is_err() {
            return Err(HostsError::InvalidIp(ip.to_string()));
        }
        let names: Vec<String> = hostnames
            .iter()
            .flat_map(|h| h.split_whitespace())
            .map(str::to_string)
            .collect();
        if names.is_empty() {
            return Err(HostsError::NoHostnames);
        }
        for n in &names {
            if !is_valid_hostname(n) {
                return Err(HostsError::InvalidHostname(n.clone()));
            }
        }
        let comment = match comment.map(str::trim) {
            Some(c) if c.contains('\n') || c.contains('\r') => return Err(HostsError::BadComment),
            Some("") | None => None,
            Some(c) => Some(c.to_string()),
        };
        Ok(Entry {
            ip: ip.to_string(),
            hostnames: names,
            comment,
            enabled,
            raw: None,
        })
    }

    pub fn render(&self) -> String {
        if let Some(raw) = &self.raw {
            return raw.clone();
        }
        let mut s = String::new();
        if !self.enabled {
            s.push_str("# ");
        }
        s.push_str(&self.ip);
        let pad = if self.ip.len() < 16 {
            16 - self.ip.len()
        } else {
            1
        };
        s.push_str(&" ".repeat(pad));
        s.push_str(&self.hostnames.join(" "));
        if let Some(c) = &self.comment {
            s.push_str(" # ");
            s.push_str(c);
        }
        s
    }

    fn view(&self, line: usize) -> EntryView {
        EntryView {
            line,
            ip: self.ip.clone(),
            hostnames: self.hostnames.clone(),
            comment: self.comment.clone(),
            enabled: self.enabled,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Line {
    /// Blank lines, comments and anything that is not a valid entry.
    Text(String),
    Entry(Entry),
}

impl Line {
    fn is_blank(&self) -> bool {
        matches!(self, Line::Text(t) if t.trim().is_empty())
    }

    fn render(&self) -> String {
        match self {
            Line::Text(t) => t.clone(),
            Line::Entry(e) => e.render(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostsFile {
    lines: Vec<Line>,
    eol: Eol,
    trailing_newline: bool,
}

impl Default for HostsFile {
    fn default() -> Self {
        HostsFile {
            lines: Vec::new(),
            eol: if cfg!(windows) { Eol::Crlf } else { Eol::Lf },
            trailing_newline: true,
        }
    }
}

impl HostsFile {
    pub fn parse(content: &str) -> HostsFile {
        let crlf = content.matches("\r\n").count();
        let lf = content.matches('\n').count();
        let eol = if crlf > 0 && crlf * 2 > lf {
            Eol::Crlf
        } else {
            Eol::Lf
        };
        HostsFile {
            lines: content.lines().map(parse_line).collect(),
            eol,
            trailing_newline: content.is_empty() || content.ends_with('\n'),
        }
    }

    pub fn render(&self) -> String {
        if self.lines.is_empty() {
            return String::new();
        }
        let eol = self.eol.as_str();
        let mut out = self
            .lines
            .iter()
            .map(Line::render)
            .collect::<Vec<_>>()
            .join(eol);
        if self.trailing_newline {
            out.push_str(eol);
        }
        out
    }

    pub fn is_crlf(&self) -> bool {
        self.eol == Eol::Crlf
    }

    pub fn set_crlf(&mut self, crlf: bool) {
        self.eol = if crlf { Eol::Crlf } else { Eol::Lf };
    }

    pub fn entries(&self) -> Vec<EntryView> {
        self.lines
            .iter()
            .enumerate()
            .filter_map(|(i, l)| match l {
                Line::Entry(e) => Some(e.view(i + 1)),
                Line::Text(_) => None,
            })
            .collect()
    }

    pub fn entry_count(&self) -> usize {
        self.lines
            .iter()
            .filter(|l| matches!(l, Line::Entry(_)))
            .count()
    }

    pub fn entry(&self, line: usize) -> Option<EntryView> {
        match line.checked_sub(1).and_then(|i| self.lines.get(i)) {
            Some(Line::Entry(e)) => Some(e.view(line)),
            _ => None,
        }
    }

    /// Add an entry after the last non-blank line. Returns its line number.
    pub fn add(&mut self, entry: Entry) -> usize {
        let pos = self
            .lines
            .iter()
            .rposition(|l| !l.is_blank())
            .map_or(self.lines.len(), |i| i + 1);
        self.lines.insert(pos, Line::Entry(entry));
        self.trailing_newline = true;
        pos + 1
    }

    pub fn update(&mut self, line: usize, entry: Entry) -> Result<(), HostsError> {
        match line.checked_sub(1).and_then(|i| self.lines.get_mut(i)) {
            Some(slot @ Line::Entry(_)) => {
                *slot = Line::Entry(entry);
                Ok(())
            }
            _ => Err(HostsError::NoSuchEntry(line)),
        }
    }

    pub fn set_enabled(&mut self, line: usize, enabled: bool) -> Result<EntryView, HostsError> {
        match line.checked_sub(1).and_then(|i| self.lines.get_mut(i)) {
            Some(Line::Entry(e)) => {
                if e.enabled != enabled {
                    e.enabled = enabled;
                    e.raw = None;
                }
                Ok(e.view(line))
            }
            _ => Err(HostsError::NoSuchEntry(line)),
        }
    }

    pub fn delete(&mut self, line: usize) -> Result<EntryView, HostsError> {
        match line.checked_sub(1).and_then(|i| self.lines.get(i)) {
            Some(Line::Entry(e)) => {
                let view = e.view(line);
                self.lines.remove(line - 1);
                Ok(view)
            }
            _ => Err(HostsError::NoSuchEntry(line)),
        }
    }

    /// Hostnames that are defined by more than one *enabled* entry.
    pub fn conflicts(&self) -> Vec<Conflict> {
        let mut map: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (i, l) in self.lines.iter().enumerate() {
            if let Line::Entry(e) = l {
                if !e.enabled {
                    continue;
                }
                for h in &e.hostnames {
                    let lines = map.entry(h.to_ascii_lowercase()).or_default();
                    if !lines.contains(&(i + 1)) {
                        lines.push(i + 1);
                    }
                }
            }
        }
        map.into_iter()
            .filter(|(_, v)| v.len() > 1)
            .map(|(hostname, lines)| Conflict { hostname, lines })
            .collect()
    }

    /// Append every entry of `other` that does not exist yet (same IP and the
    /// same set of hostnames). Returns the number of added entries.
    pub fn merge(&mut self, other: &HostsFile) -> usize {
        let key = |e: &Entry| {
            let mut names: Vec<String> =
                e.hostnames.iter().map(|h| h.to_ascii_lowercase()).collect();
            names.sort();
            (e.ip.to_ascii_lowercase(), names)
        };
        let mut known: Vec<_> = self
            .lines
            .iter()
            .filter_map(|l| match l {
                Line::Entry(e) => Some(key(e)),
                _ => None,
            })
            .collect();
        let mut added = 0;
        for l in &other.lines {
            if let Line::Entry(e) = l {
                let k = key(e);
                if !known.contains(&k) {
                    known.push(k);
                    self.add(e.clone());
                    added += 1;
                }
            }
        }
        added
    }
}

/// Short content hash used for optimistic concurrency (`If-Match`).
pub fn revision(content: &str) -> String {
    hex::encode(&Sha256::digest(content.as_bytes())[..8])
}

pub fn is_valid_hostname(h: &str) -> bool {
    let h = h.strip_suffix('.').unwrap_or(h);
    if h.is_empty() || h.len() > 253 {
        return false;
    }
    h.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    })
}

fn parse_line(raw: &str) -> Line {
    let t = raw.trim();
    if t.is_empty() {
        return Line::Text(raw.to_string());
    }
    if let Some(rest) = t.strip_prefix('#') {
        return match parse_body(rest.trim_start()) {
            Some(mut e) => {
                e.enabled = false;
                e.raw = Some(raw.to_string());
                Line::Entry(e)
            }
            None => Line::Text(raw.to_string()),
        };
    }
    match parse_body(t) {
        Some(mut e) => {
            e.raw = Some(raw.to_string());
            Line::Entry(e)
        }
        None => Line::Text(raw.to_string()),
    }
}

fn parse_body(s: &str) -> Option<Entry> {
    let (body, comment) = match s.find('#') {
        Some(i) => (
            &s[..i],
            Some(s[i + 1..].trim().to_string()).filter(|c| !c.is_empty()),
        ),
        None => (s, None),
    };
    let mut it = body.split_whitespace();
    let ip = it.next()?;
    ip.parse::<IpAddr>().ok()?;
    let hostnames: Vec<String> = it.map(str::to_string).collect();
    if hostnames.is_empty() || !hostnames.iter().all(|h| is_valid_hostname(h)) {
        return None;
    }
    Some(Entry {
        ip: ip.to_string(),
        hostnames,
        comment,
        enabled: true,
        raw: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "# Copyright\n\n127.0.0.1\tlocalhost\n::1 localhost ip6-localhost # loopback\n#10.0.0.5 dev.example.com\n# just a comment\n";

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn roundtrip_is_lossless() {
        assert_eq!(HostsFile::parse(SAMPLE).render(), SAMPLE);
        assert_eq!(HostsFile::parse("").render(), "");
        let no_nl = "127.0.0.1 a";
        assert_eq!(HostsFile::parse(no_nl).render(), no_nl);
    }

    #[test]
    fn parses_enabled_disabled_and_comments() {
        let f = HostsFile::parse(SAMPLE);
        let e = f.entries();
        assert_eq!(e.len(), 3);
        assert_eq!(e[0].line, 3);
        assert!(e[0].enabled);
        assert_eq!(e[1].comment.as_deref(), Some("loopback"));
        assert!(!e[2].enabled);
        assert_eq!(e[2].hostnames, vec!["dev.example.com"]);
    }

    #[test]
    fn crlf_is_preserved() {
        let src = "127.0.0.1 a\r\n127.0.0.1 b\r\n";
        let mut f = HostsFile::parse(src);
        assert_eq!(f.render(), src);
        f.add(Entry::new("10.0.0.1", &names(&["c"]), None, true).unwrap());
        assert!(f.render().ends_with("c\r\n"));
        assert!(!f.render().contains("\n\n"));
    }

    #[test]
    fn add_update_delete_toggle() {
        let mut f = HostsFile::parse(SAMPLE);
        let line = f.add(
            Entry::new(
                "10.1.1.1",
                &names(&["new.test", "alias.test"]),
                Some("hi"),
                true,
            )
            .unwrap(),
        );
        assert_eq!(f.entry(line).unwrap().hostnames.len(), 2);
        assert!(f
            .render()
            .contains("10.1.1.1        new.test alias.test # hi"));

        f.update(
            line,
            Entry::new("10.1.1.2", &names(&["new.test"]), None, true).unwrap(),
        )
        .unwrap();
        assert_eq!(f.entry(line).unwrap().ip, "10.1.1.2");

        let v = f.set_enabled(line, false).unwrap();
        assert!(!v.enabled);
        assert!(f.render().contains("# 10.1.1.2"));

        f.delete(line).unwrap();
        assert!(f.entry(line).is_none());
        assert_eq!(f.delete(2), Err(HostsError::NoSuchEntry(2)));
        assert_eq!(f.delete(0), Err(HostsError::NoSuchEntry(0)));
    }

    #[test]
    fn unmodified_lines_stay_byte_identical() {
        let mut f = HostsFile::parse(SAMPLE);
        f.set_enabled(5, true).unwrap();
        let out = f.render();
        assert!(out.contains("127.0.0.1\tlocalhost\n"));
        assert!(out.contains("10.0.0.5        dev.example.com\n"));
    }

    #[test]
    fn validation() {
        assert!(matches!(
            Entry::new("999.1.1.1", &names(&["a"]), None, true),
            Err(HostsError::InvalidIp(_))
        ));
        assert!(matches!(
            Entry::new("1.1.1.1", &names(&[]), None, true),
            Err(HostsError::NoHostnames)
        ));
        assert!(matches!(
            Entry::new("1.1.1.1", &names(&["-bad.com"]), None, true),
            Err(HostsError::InvalidHostname(_))
        ));
        assert!(matches!(
            Entry::new("1.1.1.1", &names(&["a"]), Some("x\ny"), true),
            Err(HostsError::BadComment)
        ));
        assert!(Entry::new("::1", &names(&["a_b.example.com."]), None, true).is_ok());
    }

    #[test]
    fn conflicts_and_merge() {
        let mut f = HostsFile::parse("1.1.1.1 a.test\n2.2.2.2 A.test\n#3.3.3.3 a.test\n");
        let c = f.conflicts();
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].lines, vec![1, 2]);

        let other = HostsFile::parse("1.1.1.1 a.test\n9.9.9.9 z.test\n");
        assert_eq!(f.merge(&other), 1);
        assert_eq!(f.entry_count(), 4);
    }

    #[test]
    fn revision_changes_with_content() {
        assert_eq!(revision("a"), revision("a"));
        assert_ne!(revision("a"), revision("b"));
        assert_eq!(revision("a").len(), 16);
    }
}
