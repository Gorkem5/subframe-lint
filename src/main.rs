mod frame;
mod parse;

use std::process;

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
    let session = parse::parse_session(path, &text);
    for e in &session.errors {
        println!("{}:{}:{}: {}", path, e.line, e.col + 1, e.msg);
    }
    println!("{} frames, {} errors", session.frames.len(), session.errors.len());
}
