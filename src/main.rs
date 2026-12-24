mod calib;
mod diag;
mod frame;
mod lint;
mod parse;
mod quality;

use std::io::IsTerminal;
use std::process;

use diag::{Diagnostic, Style};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("usage: subframe-lint <frames.csv>");
        process::exit(2);
    }
    let path = &args[0];
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("can't read {}: {}", path, e);
            process::exit(2);
        }
    };

    let color = std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none();
    let st = Style { color };

    let session = parse::parse_session(path, &text);
    let mut diags: Vec<Diagnostic> = session.errors.iter().map(Diagnostic::from_parse_error).collect();
    diags.extend(lint::run(&session, &lint::Limits::default()));
    diags.sort_by_key(|d| d.line);

    for d in &diags {
        println!("{}", diag::render(d, &session, &st));
    }
    print!("{}", diag::summary(&diags, &st));
    if diags.iter().any(|d| d.severity == diag::Severity::Error) {
        process::exit(1);
    }
}
