//! 仅用于 CI。Cargo 把 caret-ffi 的 rlib 与整份静态库交给同一个 rustc 进程。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use std::ffi::{OsStr, OsString};

fn builds_ffi_archive(args: &[OsString]) -> bool {
    let has = |flag: &str, value: &str| {
        let joined = format!("{flag}={value}");
        args.windows(2)
            .any(|pair| pair[0] == flag && pair[1] == value)
            || args.iter().any(|arg| arg == OsStr::new(&joined))
    };
    has("--crate-name", "caret_ffi") && has("--crate-type", "staticlib")
}

#[cfg(not(test))]
fn main() -> std::io::Result<()> {
    use std::{env, io, process::Command};

    let mut argv = env::args_os().skip(1);
    let compiler = argv.next().ok_or(io::ErrorKind::InvalidInput)?;
    let args = argv.collect::<Vec<_>>();
    let mut command = if builds_ffi_archive(&args) {
        eprintln!("Compiling caret_ffi staticlib outside sccache");
        Command::new(compiler)
    } else {
        let mut cache = Command::new(env::var_os("CARET_SCCACHE").ok_or(io::ErrorKind::NotFound)?);
        cache.arg(compiler);
        cache
    };
    command.args(args);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        Err(command.exec())
    }
    #[cfg(not(unix))]
    std::process::exit(command.status()?.code().unwrap_or(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_only_the_combined_ffi_archive() {
        let bypass = |args: &str| {
            builds_ffi_archive(
                &args
                    .split_whitespace()
                    .map(OsString::from)
                    .collect::<Vec<_>>(),
            )
        };
        assert!(bypass(
            "--crate-name caret_ffi --crate-type rlib --crate-type staticlib"
        ));
        assert!(bypass("--crate-type=staticlib --crate-name=caret_ffi"));
        assert!(!bypass("--crate-name caret_ffi --crate-type rlib"));
        assert!(!bypass("--crate-name caret_ffi --test"));
        assert!(!bypass("--crate-name another --crate-type staticlib"));
        assert!(!bypass("-vV"));
    }
}
