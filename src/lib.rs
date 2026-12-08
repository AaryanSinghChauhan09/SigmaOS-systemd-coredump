#![forbid(unsafe_code)]
// SPDX-License-Identifier: GPL-3.0-or-later
//! SigmaOS-systemd-coredump: coredumpctl backend + coredump model.
//!
//! Wraps `coredumpctl` (systemd-coredump) for listing, inspecting and
//! extracting kernel-generated core dumps:
//!
//! - `coredumpctl list` — tabular parse (TIME PID UID GID SIG
//!   COREFILE EXE SIZE).
//! - `coredumpctl info <match>` — key=value block parse.
//! - `coredumpctl debug <match>` — gdb invocation argv builder.
//! - `coredumpctl dump <match>` — write core to file.
//!
//! `SIGMAOS_COREDUMPCTL` overrides the binary for tests.

use std::io;
use std::process::Command;

fn coredumpctl_bin() -> String {
    std::env::var("SIGMAOS_COREDUMPCTL").unwrap_or_else(|_| "coredumpctl".into())
}

fn run(args: &[&str]) -> io::Result<std::process::Output> {
    Command::new(coredumpctl_bin()).args(args).output()
}

/// One row from `coredumpctl list`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Coredump {
    /// Timestamp string (as printed).
    pub time: String,
    /// PID.
    pub pid: u32,
    /// UID.
    pub uid: u32,
    /// GID.
    pub gid: u32,
    /// Signal name (SIGSEGV etc) or "-".
    pub signal: String,
    /// COREFILE column: "missing", "none", or a path/pointer.
    pub corefile: String,
    /// EXE path.
    pub exe: String,
    /// SIZE (human string).
    pub size: String,
}

impl Coredump {
    /// Whether a core file is actually stored.
    pub fn has_core(&self) -> bool {
        !matches!(self.corefile.as_str(), "missing" | "none" | "-")
    }
    /// Match spec for `info`/`debug`/`dump` (pid or exe substring).
    pub fn spec(&self) -> String {
        if self.pid > 0 {
            self.pid.to_string()
        } else {
            self.exe.clone()
        }
    }
}

/// Parse `coredumpctl list` output (skip header).
pub fn parse_list(out: &str) -> Vec<Coredump> {
    let mut v = Vec::new();
    for line in out.lines() {
        let t = line.trim_end();
        if t.trim().is_empty() || t.starts_with("TIME") {
            continue;
        }
        // Columns: TIME(3 tokens: "Wed 2026-10-14 16:38:36 IST") PID UID
        // GID SIG COREFILE EXE... SIZE. EXE path may contain spaces —
        // SIZE is last token.
        let parts: Vec<&str> = t.split_whitespace().collect();
        if parts.len() < 9 {
            continue;
        }
        // time = first 4 tokens (dow date time tz)
        let time = parts[..4].join(" ");
        let rest = &parts[4..];
        // rest: PID UID GID SIG COREFILE EXE... SIZE
        if rest.len() < 6 {
            continue;
        }
        let pid = rest[0].parse().unwrap_or(0);
        let uid = rest[1].parse().unwrap_or(0);
        let gid = rest[2].parse().unwrap_or(0);
        let signal = rest[3].to_string();
        let corefile = rest[4].to_string();
        let size = rest.last().unwrap_or(&"").to_string();
        let exe = rest[5..rest.len() - 1].join(" ");
        v.push(Coredump {
            time,
            pid,
            uid,
            gid,
            signal,
            corefile,
            exe,
            size,
        });
    }
    v
}

/// List coredumps via coredumpctl.
pub fn list() -> io::Result<Vec<Coredump>> {
    let out = run(&["list", "--no-pager"])?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        // "No coredumps found" is not an error
        if err.contains("No coredumps") {
            return Ok(Vec::new());
        }
        return Err(io::Error::other(format!(
            "coredumpctl list failed: {}",
            err.trim()
        )));
    }
    Ok(parse_list(&String::from_utf8_lossy(&out.stdout)))
}

/// `info` for a match spec → key/value map.
pub fn info(spec: &str) -> io::Result<BTreeMapLite> {
    let out = run(&["info", spec, "--no-pager"])?;
    if !out.status.success() {
        return Err(io::Error::other(format!(
            "coredumpctl info {spec} failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(parse_info(&String::from_utf8_lossy(&out.stdout)))
}

/// Simple ordered map for info output.
pub type BTreeMapLite = Vec<(String, String)>;

/// Parse `coredumpctl info` output: `Key: value` lines (keys are
/// right-aligned/indented in real output) plus deeper-indented
/// continuation blocks.
pub fn parse_info(out: &str) -> BTreeMapLite {
    let mut v = Vec::new();
    for line in out.lines() {
        let t = line.trim_end();
        if t.trim().is_empty() {
            continue;
        }
        let trimmed = t.trim_start();
        // A key line: starts with a letter, has ': ' before any '/',
        // and the key part is only letters/spaces/parens.
        let is_key = trimmed
            .find(':')
            .map(|c| {
                let key = &trimmed[..c];
                !key.is_empty()
                    && key.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
                    && key
                        .chars()
                        .all(|c| c.is_ascii_alphabetic() || c == ' ' || c == '(' || c == ')')
            })
            .unwrap_or(false);
        if is_key {
            let c = trimmed.find(':').unwrap();
            let k = trimmed[..c].trim().to_string();
            let val = trimmed[c + 1..].trim().to_string();
            v.push((k, val));
        } else if let Some(last) = v.last_mut() {
            // continuation line (module paths, stack frames)
            last.1.push('\n');
            last.1.push_str(trimmed);
        }
    }
    v
}

/// Get a single field from info output.
pub fn info_get<'a>(info: &'a BTreeMapLite, key: &str) -> Option<&'a str> {
    info.iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v.as_str())
}

/// `debug` argv: gdb invocation coredumpctl would run.
pub fn debug_argv(spec: &str) -> Vec<String> {
    vec![coredumpctl_bin(), "debug".into(), spec.into()]
}

/// `dump` argv: extract core to stdout/file.
pub fn dump_argv(spec: &str, output: Option<&str>) -> Vec<String> {
    let mut v = vec![coredumpctl_bin(), "dump".into(), spec.into()];
    if let Some(o) = output {
        v.push("--output".into());
        v.push(o.into());
    }
    v
}

/// Whether coredumpctl exists.
pub fn available() -> bool {
    Command::new(coredumpctl_bin())
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Journal-based fallback: parse `journalctl -u systemd-coredump`
/// for stored cores when coredumpctl is unavailable.
pub fn journal_entries() -> io::Result<Vec<String>> {
    let out = Command::new("journalctl")
        .args(["-u", "systemd-coredump", "--no-pager", "-o", "cat"])
        .output()?;
    if !out.status.success() {
        return Ok(Vec::new());
    }
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::to_string)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_real_list() {
        let out = "TIME                            PID  UID  GID SIG     COREFILE EXE                                                                                                                             SIZE\n\
                   Wed 2026-10-14 16:38:36 IST   14431 1000 1000 SIGABRT missing  /tmp/test_sigmasnapshot                                                                                                            -\n\
                   Mon 2026-10-19 10:17:24 IST   10061 1000 1000 SIGILL  missing  /opt/google/chrome/chrome                                                                                                          -\n";
        let v = parse_list(out);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].pid, 14431);
        assert_eq!(v[0].signal, "SIGABRT");
        assert!(!v[0].has_core());
        assert_eq!(v[1].exe, "/opt/google/chrome/chrome");
    }

    #[test]
    fn parse_list_with_core() {
        let out = "TIME                            PID  UID  GID SIG     COREFILE EXE SIZE\n\
                   Wed 2026-10-14 16:38:36 IST   14431 1000 1000 SIGSEGV present  /bin/foo 1.2M\n";
        let v = parse_list(out);
        assert_eq!(v.len(), 1);
        assert!(v[0].has_core());
        assert_eq!(v[0].size, "1.2M");
    }

    #[test]
    fn parse_info_block() {
        let out = "           PID: 1234 (foo)\n         Signal: 11 (SEGV)\n     Timestamp: Wed 2026-10-14 16:38:36 IST\n  Coredump exe: /bin/foo\n           Size: 1.2M\n";
        let info = parse_info(out);
        assert_eq!(info_get(&info, "PID").unwrap(), "1234 (foo)");
        assert_eq!(info_get(&info, "Coredump exe").unwrap(), "/bin/foo");
    }

    #[test]
    fn live_coredumpctl() {
        if !available() {
            eprintln!("skip: coredumpctl unavailable");
            return;
        }
        let v = list().unwrap();
        eprintln!("{} coredumps", v.len());
        if !v.is_empty() {
            let spec = v[0].spec();
            let info = info(&spec).unwrap();
            assert!(!info.is_empty());
        }
    }
}
