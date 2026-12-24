mod calib;
mod config;
mod diag;
mod frame;
mod json;
mod lint;
mod parse;
mod quality;

use std::io::IsTerminal;
use std::path::Path;
use std::process;

use config::Config;
use diag::{Diagnostic, Severity, Style};

const USAGE: &str = "subframe-lint - check an astrophotography frame list before stacking

usage: subframe-lint [options] <frames.csv>

options:
  --config <file>     read thresholds/allow list from a toml file
                      (default: subframe-lint.toml next to the csv or in the current dir)
  --allow <rule>      silence a rule, by code (W203) or name (flat-level). repeatable
  --deny-warnings     exit with 1 if there are any warnings
  --format <text|json>  output format (default text)
  --no-color          never use colour
  --list-rules        print all rules and exit
  -h, --help          this text
  -V, --version       version

exit code: 0 ok, 1 errors found (or warnings with --deny-warnings), 2 bad usage / unreadable files
";

struct Args {
    path: Option<String>,
    config: Option<String>,
    allow: Vec<String>,
    deny_warnings: bool,
    no_color: bool,
    list_rules: bool,
    json: bool,
}

fn die(msg: &str) -> ! {
    eprintln!("subframe-lint: {}", msg);
    process::exit(2);
}

fn parse_args() -> Args {
    let mut a = Args {
        path: None,
        config: None,
        allow: vec![],
        deny_warnings: false,
        no_color: false,
        list_rules: false,
        json: false,
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                print!("{}", USAGE);
                process::exit(0);
            }
            "-V" | "--version" => {
                println!("subframe-lint {}", env!("CARGO_PKG_VERSION"));
                process::exit(0);
            }
            "--config" => {
                a.config = Some(it.next().unwrap_or_else(|| die("--config needs a file")))
            }
            "--allow" => {
                let r = it.next().unwrap_or_else(|| die("--allow needs a rule"));
                if !config::is_known_rule(&r) {
                    die(&format!("unknown rule `{}` (try --list-rules)", r));
                }
                if r.eq_ignore_ascii_case("E001") || r.eq_ignore_ascii_case("parse-error") {
                    die("parse errors can't be allowed, fix the csv");
                }
                a.allow.push(r);
            }
            "--format" => match it.next().as_deref() {
                Some("json") => a.json = true,
                Some("text") => a.json = false,
                _ => die("--format takes `text` or `json`"),
            },
            "--deny-warnings" => a.deny_warnings = true,
            "--no-color" => a.no_color = true,
            "--list-rules" => a.list_rules = true,
            s if s.starts_with('-') => die(&format!("unknown option `{}`", s)),
            _ => {
                if a.path.is_some() {
                    die("only one csv file at a time please");
                }
                a.path = Some(arg);
            }
        }
    }
    a
}

fn load_config(args: &Args, csv_path: &str) -> Config {
    let explicit = args.config.is_some();
    let candidates: Vec<String> = match &args.config {
        Some(p) => vec![p.clone()],
        None => {
            let mut v = Vec::new();
            if let Some(dir) = Path::new(csv_path).parent() {
                v.push(dir.join("subframe-lint.toml").to_string_lossy().to_string());
            }
            v.push("subframe-lint.toml".to_string());
            v
        }
    };
    for c in candidates {
        match std::fs::read_to_string(&c) {
            Ok(text) => {
                return Config::parse(&text, &c).unwrap_or_else(|e| die(&e));
            }
            Err(e) => {
                if explicit {
                    die(&format!("can't read config {}: {}", c, e));
                }
            }
        }
    }
    Config::default()
}

fn main() {
    let args = parse_args();

    if args.list_rules {
        for (code, name, desc) in config::RULES {
            println!("{:5} {:20} {}", code, name, desc);
        }
        return;
    }

    let path = match &args.path {
        Some(p) => p.clone(),
        None => {
            eprint!("{}", USAGE);
            process::exit(2);
        }
    };
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) => die(&format!("can't read {}: {}", path, e)),
    };

    let mut cfg = load_config(&args, &path);
    cfg.allow.extend(args.allow.iter().cloned());
    cfg.deny_warnings |= args.deny_warnings;

    let color =
        !args.no_color && std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none();
    let st = Style { color };

    let session = parse::parse_session(&path, &text);
    let mut diags: Vec<Diagnostic> = session
        .errors
        .iter()
        .map(Diagnostic::from_parse_error)
        .collect();
    diags.extend(lint::run(&session, &cfg.limits));
    diags.retain(|d| !cfg.is_allowed(d.code, d.name));
    diags.sort_by_key(|d| d.line);

    if args.json {
        print!("{}", json::render(&diags, &session));
    } else {
        for d in &diags {
            println!("{}", diag::render(d, &session, &st));
        }
        print!("{}", diag::summary(&diags, &st));
    }

    let has_err = diags.iter().any(|d| d.severity == Severity::Error);
    if has_err || (cfg.deny_warnings && !diags.is_empty()) {
        process::exit(1);
    }
}
