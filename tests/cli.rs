use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_subframe-lint"))
}

fn example(name: &str) -> String {
    format!("{}/examples/{}", env!("CARGO_MANIFEST_DIR"), name)
}

#[test]
fn clean_session_exits_zero() {
    let out = bin().arg(example("clean-m42.csv")).output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&out.stdout).contains("no problems found"));
}

#[test]
fn pelican_has_errors() {
    let out = bin()
        .arg(example("pelican-narrowband.csv"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let s = String::from_utf8_lossy(&out.stdout);
    assert!(s.contains("error[E101]"));
    assert!(s.contains("error[E201]"));
    assert!(s.contains("warning[W301]"));
    // no colour codes when not a tty
    assert!(!s.contains('\x1b'));
}

#[test]
fn allow_silences_rules() {
    let out = bin()
        .args([
            "--allow",
            "missing-darks",
            "--allow",
            "E201",
            "--allow",
            "E305",
        ])
        .arg(example("pelican-narrowband.csv"))
        .output()
        .unwrap();
    let s = String::from_utf8_lossy(&out.stdout);
    assert!(!s.contains("E101"));
    assert!(!s.contains("E201"));
    // only warnings left
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn deny_warnings_changes_exit_code() {
    let args = ["--allow", "E101", "--allow", "E201"];
    let ok = bin()
        .args(args)
        .arg(example("pelican-narrowband.csv"))
        .output()
        .unwrap();
    assert_eq!(ok.status.code(), Some(0));
    let bad = bin()
        .args(args)
        .arg("--deny-warnings")
        .arg(example("pelican-narrowband.csv"))
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(1));
}

#[test]
fn config_file_is_used() {
    let out = bin()
        .args(["--config", &example("rig.toml")])
        .arg(example("pelican-narrowband.csv"))
        .output()
        .unwrap();
    let s = String::from_utf8_lossy(&out.stdout);
    // few-lights is allowed in rig.toml
    assert!(!s.contains("W307"));
    // min_bias = 30 so the message changes
    assert!(s.contains("(30 wanted)"), "{}", s);
}

#[test]
fn bad_usage() {
    let out = bin().arg("--nope").output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    let out = bin().arg("does-not-exist.csv").output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    let out = bin().args(["--allow", "banana", "x.csv"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn json_output() {
    let out = bin()
        .args(["--format", "json"])
        .arg(example("pelican-narrowband.csv"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let s = String::from_utf8_lossy(&out.stdout);
    assert!(s.starts_with("{\n"));
    assert!(s.contains("\"code\": \"E101\""));
    assert!(s.contains("\"summary\": {\"errors\": 3"));
    // no human readable output mixed in
    assert!(!s.contains("-->"));
    // poor man's validity check, there is no json parser in the deps
    assert_eq!(s.matches('{').count(), s.matches('}').count());
    assert_eq!(s.matches('[').count(), s.matches(']').count());
}

#[test]
fn json_windows_paths() {
    let out = bin()
        .args(["--format", "json"])
        .arg(example("windows-export.csv"))
        .output()
        .unwrap();
    let s = String::from_utf8_lossy(&out.stdout);
    assert!(
        s.contains("D:\\\\Astro\\\\NGC7000\\\\Lights\\\\Ha_180s_0002.fits"),
        "{}",
        s
    );
    // every backslash in the output has to be part of a valid escape
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' {
            assert!(
                matches!(b[i + 1], b'"' | b'\\' | b'n' | b'r' | b't' | b'u' | b'/'),
                "bad escape at {}: {}",
                i,
                &s[i.saturating_sub(10)..(i + 10).min(s.len())]
            );
            i += 2;
        } else {
            i += 1;
        }
    }
}

#[test]
fn list_rules() {
    let out = bin().arg("--list-rules").output().unwrap();
    let s = String::from_utf8_lossy(&out.stdout);
    assert!(s.contains("missing-darks"));
    assert!(s.contains("flat-level"));
}
