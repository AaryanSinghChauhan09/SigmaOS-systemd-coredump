#![forbid(unsafe_code)]
//! SigmaOS-systemd-coredump — coredumpctl CLI.
//!
//! Commands:
//!   list [match]     list coredumps (optional exe/pid filter)
//!   info <match>     show coredump details
//!   get <match> <key>  single info field
//!   debug <match>    run coredumpctl debug (gdb)
//!   dump <match> [file]  extract core file
//!   journal          systemd-coredump journal entries
//!
//! Env: SIGMAOS_COREDUMPCTL.

use std::process::ExitCode;

use systemd_coredump::{available, debug_argv, dump_argv, info, info_get, journal_entries, list};

fn fail(msg: impl std::fmt::Display) -> ExitCode {
    eprintln!("sigmaos-coredump: {msg}");
    ExitCode::from(1)
}

fn usage() -> ExitCode {
    eprintln!("usage: sigmaos-coredump <list|info|get|debug|dump|journal> ...");
    ExitCode::from(2)
}

fn need() -> Result<(), ExitCode> {
    if available() {
        Ok(())
    } else {
        Err(fail("coredumpctl not available"))
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        return usage();
    };
    match cmd.as_str() {
        "list" => {
            if let Err(e) = need() {
                return e;
            }
            match list() {
                Ok(cs) => {
                    if cs.is_empty() {
                        println!("no coredumps");
                    } else {
                        for c in cs {
                            println!(
                                "{} pid={} {} {} {} {}",
                                c.time,
                                c.pid,
                                c.signal,
                                if c.has_core() { "core" } else { "----" },
                                c.exe,
                                c.size
                            );
                        }
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
        "info" => {
            let Some(spec) = args.get(1) else {
                return usage();
            };
            if let Err(e) = need() {
                return e;
            }
            match info(spec) {
                Ok(kv) => {
                    for (k, v) in kv {
                        println!("{k}: {v}");
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
        "get" => {
            let (Some(spec), Some(key)) = (args.get(1), args.get(2)) else {
                return usage();
            };
            if let Err(e) = need() {
                return e;
            }
            match info(spec).map(|kv| info_get(&kv, key).map(str::to_string)) {
                Ok(Some(v)) => {
                    println!("{v}");
                    ExitCode::SUCCESS
                }
                Ok(None) => fail(format!("no field '{key}'")),
                Err(e) => fail(e),
            }
        }
        "debug" | "dump" => {
            let Some(spec) = args.get(1) else {
                return usage();
            };
            if let Err(e) = need() {
                return e;
            }
            let argv = if cmd == "debug" {
                debug_argv(spec)
            } else {
                dump_argv(spec, args.get(2).map(String::as_str))
            };
            match std::process::Command::new(&argv[0])
                .args(&argv[1..])
                .status()
            {
                Ok(s) => {
                    if s.success() {
                        ExitCode::SUCCESS
                    } else {
                        ExitCode::from(1)
                    }
                }
                Err(e) => fail(e),
            }
        }
        "journal" => match journal_entries() {
            Ok(lines) => {
                for l in lines {
                    println!("{l}");
                }
                ExitCode::SUCCESS
            }
            Err(e) => fail(e),
        },
        _ => usage(),
    }
}
