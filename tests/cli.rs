//! The command line, run as a separate program.

use std::process::{Command, Stdio};

#[test]
fn a_reader_that_stops_early_is_fine() {
    for option in ["--help", "--json"] {
        let mut c = Command::new(env!("CARGO_BIN_EXE_tlig-benchmark")).arg(option).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        drop(c.stdout.take());
        let out = c.wait_with_output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stderr), "", "{option}");
    }
}

#[test]
fn unknown_options_are_refused() {
    let out = Command::new(env!("CARGO_BIN_EXE_tlig-benchmark")).arg("--nope").output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("unknown option --nope"));
}
