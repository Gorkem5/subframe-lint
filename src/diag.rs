use crate::parse::{ParseError, Session};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Warning,
    Error,
}

impl Severity {
    fn word(&self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Diagnostic {
    /// short code like W102
    pub code: &'static str,
    /// kebab-case name, can be used with --allow too
    pub name: &'static str,
    pub severity: Severity,
    pub message: String,
    /// 1-based line in the csv
    pub line: usize,
    /// byte offset + length of the highlighted bit
    pub col: usize,
    pub len: usize,
    /// text that goes next to the carets
    pub label: String,
    pub notes: Vec<String>,
    pub help: Option<String>,
}

impl Diagnostic {
    pub fn from_parse_error(e: &ParseError) -> Diagnostic {
        Diagnostic {
            code: "E001",
            name: "parse-error",
            severity: Severity::Error,
            message: e.msg.clone(),
            line: e.line,
            col: e.col,
            len: e.len,
            label: String::new(),
            notes: vec![],
            help: None,
        }
    }
}

pub struct Style {
    pub color: bool,
}

impl Style {
    fn paint(&self, code: &str, s: &str) -> String {
        if self.color {
            format!("\x1b[{}m{}\x1b[0m", code, s)
        } else {
            s.to_string()
        }
    }
    fn red(&self, s: &str) -> String {
        self.paint("1;31", s)
    }
    fn yellow(&self, s: &str) -> String {
        self.paint("1;33", s)
    }
    fn blue(&self, s: &str) -> String {
        self.paint("1;34", s)
    }
    fn bold(&self, s: &str) -> String {
        self.paint("1", s)
    }
    fn sev(&self, sev: Severity, s: &str) -> String {
        match sev {
            Severity::Error => self.red(s),
            Severity::Warning => self.yellow(s),
        }
    }
}

pub fn render(d: &Diagnostic, session: &Session, st: &Style) -> String {
    let mut out = String::new();
    let head = format!("{}[{}]", d.severity.word(), d.code);
    out.push_str(&format!(
        "{}{}\n",
        st.sev(d.severity, &format!("{}: ", head)),
        st.bold(&d.message)
    ));

    let src = session
        .lines
        .get(d.line.wrapping_sub(1))
        .map(|s| s.as_str())
        .unwrap_or("");
    let num = d.line.to_string();
    let pad = " ".repeat(num.len());

    // chars, not bytes, so the carets line up when someone has a degree sign in a path
    let col = d.col.min(src.len());
    let end = (d.col + d.len).min(src.len());
    let lead = src.get(..col).map(|s| s.chars().count()).unwrap_or(col);
    let width = src
        .get(col..end)
        .map(|s| s.chars().count())
        .unwrap_or(1)
        .max(1);

    out.push_str(&format!(
        "{}{} {}:{}:{}\n",
        pad,
        st.blue("-->"),
        session.path,
        d.line,
        lead + 1
    ));
    out.push_str(&format!("{} {}\n", pad, st.blue("|")));
    // tabs would throw the carets off, show them as one space
    let shown = src.replace('\t', " ");
    out.push_str(&format!("{} {} {}\n", st.blue(&num), st.blue("|"), shown));
    let carets = format!("{}{}", " ".repeat(lead), "^".repeat(width));
    let label = if d.label.is_empty() {
        String::new()
    } else {
        format!(" {}", d.label)
    };
    out.push_str(&format!(
        "{} {} {}{}\n",
        pad,
        st.blue("|"),
        st.sev(d.severity, &carets),
        st.sev(d.severity, &label)
    ));
    if !d.notes.is_empty() || d.help.is_some() {
        out.push_str(&format!("{} {}\n", pad, st.blue("|")));
    }
    for n in &d.notes {
        out.push_str(&format!(
            "{} {} {}: {}\n",
            pad,
            st.blue("="),
            st.bold("note"),
            n
        ));
    }
    if let Some(h) = &d.help {
        out.push_str(&format!(
            "{} {} {}: {}\n",
            pad,
            st.blue("="),
            st.bold("help"),
            h
        ));
    }
    out
}

pub fn summary(diags: &[Diagnostic], st: &Style) -> String {
    let errors = diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .count();
    let warnings = diags.len() - errors;
    if diags.is_empty() {
        return format!("{}: no problems found\n", st.bold("subframe-lint"));
    }
    let mut parts = Vec::new();
    if errors > 0 {
        parts.push(format!(
            "{} error{}",
            errors,
            if errors == 1 { "" } else { "s" }
        ));
    }
    if warnings > 0 {
        parts.push(format!(
            "{} warning{}",
            warnings,
            if warnings == 1 { "" } else { "s" }
        ));
    }
    let word = if errors > 0 {
        st.red("error")
    } else {
        st.yellow("warning")
    };
    format!("{}: subframe-lint found {}\n", word, parts.join(" and "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse_session;

    #[test]
    fn renders_plain() {
        let s = parse_session("run.csv", "file,type,exp,gain\na.fits,light,xx,100\n");
        let d = Diagnostic::from_parse_error(&s.errors[0]);
        let out = render(&d, &s, &Style { color: false });
        let expect = "error[E001]: bad exposure `xx`
 --> run.csv:2:14
  |
2 | a.fits,light,xx,100
  |              ^^
";
        assert_eq!(out, expect);
    }

    #[test]
    fn notes_and_help() {
        let s = parse_session("run.csv", "file,type,exp,gain\na.fits,light,10,100\n");
        let d = Diagnostic {
            code: "W999",
            name: "test",
            severity: Severity::Warning,
            message: "hello".into(),
            line: 2,
            col: 0,
            len: 6,
            label: "this one".into(),
            notes: vec!["first".into()],
            help: Some("try again".into()),
        };
        let out = render(&d, &s, &Style { color: false });
        assert!(out.contains("^^^^^^ this one"));
        assert!(out.contains("= note: first"));
        assert!(out.contains("= help: try again"));
    }

    #[test]
    fn carets_with_multibyte_chars() {
        let s = parse_session("run.csv", "file,type,exp,gain\nråw/ø°.fits,light,xx,100\n");
        let d = Diagnostic::from_parse_error(&s.errors[0]);
        let out = render(&d, &s, &Style { color: false });
        let lines: Vec<&str> = out.lines().collect();
        // the caret line must start under the "xx"
        let src_line = lines[3];
        let caret_line = lines[4];
        let xx_at = src_line.chars().position(|c| c == 'x').unwrap();
        let caret_at = caret_line.chars().position(|c| c == '^').unwrap();
        assert_eq!(xx_at, caret_at);
    }

    #[test]
    fn summary_counts() {
        let s = parse_session("run.csv", "file,type,exp,gain\na.fits,light,xx,100\n");
        let d = Diagnostic::from_parse_error(&s.errors[0]);
        assert_eq!(
            summary(&[], &Style { color: false }),
            "subframe-lint: no problems found\n"
        );
        assert!(summary(&[d], &Style { color: false }).contains("1 error\n"));
    }
}
