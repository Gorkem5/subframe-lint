use crate::diag::{Diagnostic, Severity};
use crate::parse::Session;

fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

fn opt(s: &Option<String>) -> String {
    match s {
        Some(x) => esc(x),
        None => "null".to_string(),
    }
}

pub fn render(diags: &[Diagnostic], session: &Session) -> String {
    let errors = diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .count();
    let mut out = String::new();
    out.push_str("{\n");
    out.push_str(&format!("  \"file\": {},\n", esc(&session.path)));
    out.push_str(&format!("  \"frames\": {},\n", session.frames.len()));
    out.push_str("  \"diagnostics\": [");
    for (i, d) in diags.iter().enumerate() {
        let src = session
            .lines
            .get(d.line.wrapping_sub(1))
            .map(|s| s.as_str())
            .unwrap_or("");
        let col = src
            .get(..d.col.min(src.len()))
            .map(|s| s.chars().count())
            .unwrap_or(d.col)
            + 1;
        let len = src
            .get(d.col.min(src.len())..(d.col + d.len).min(src.len()))
            .map(|s| s.chars().count())
            .unwrap_or(d.len);
        if i > 0 {
            out.push(',');
        }
        out.push_str("\n    {");
        out.push_str(&format!("\"code\": {}, ", esc(d.code)));
        out.push_str(&format!("\"name\": {}, ", esc(d.name)));
        let sev = if d.severity == Severity::Error {
            "error"
        } else {
            "warning"
        };
        out.push_str(&format!("\"severity\": {}, ", esc(sev)));
        out.push_str(&format!("\"message\": {}, ", esc(&d.message)));
        out.push_str(&format!(
            "\"line\": {}, \"column\": {}, \"length\": {}, ",
            d.line, col, len
        ));
        out.push_str(&format!("\"label\": {}, ", esc(&d.label)));
        let notes: Vec<String> = d.notes.iter().map(|n| esc(n)).collect();
        out.push_str(&format!("\"notes\": [{}], ", notes.join(", ")));
        out.push_str(&format!("\"help\": {}", opt(&d.help)));
        out.push('}');
    }
    if !diags.is_empty() {
        out.push_str("\n  ");
    }
    out.push_str("],\n");
    out.push_str(&format!(
        "  \"summary\": {{\"errors\": {}, \"warnings\": {}}}\n",
        errors,
        diags.len() - errors
    ));
    out.push_str("}\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse_session;

    #[test]
    fn empty_list() {
        let s = parse_session("a.csv", "file,type,exp,gain\n");
        let j = render(&[], &s);
        assert!(j.contains("\"diagnostics\": []"));
        assert!(j.contains("\"errors\": 0"));
    }

    #[test]
    fn one_error() {
        let s = parse_session("a.csv", "file,type,exp,gain\nx.fits,light,zz,100\n");
        let d = Diagnostic::from_parse_error(&s.errors[0]);
        let j = render(&[d], &s);
        assert!(j.contains("\"code\": \"E001\""));
        assert!(j.contains("\"line\": 2"));
        assert!(j.contains("\"column\": 14"));
        assert!(j.contains("\"help\": null"));
        assert!(j.contains("\"errors\": 1, \"warnings\": 0"));
    }

    #[test]
    fn quotes_are_escaped() {
        assert_eq!(esc("a \"b\"\nc"), "\"a \\\"b\\\"\\nc\"");
    }

    #[test]
    fn backslashes_are_escaped() {
        assert_eq!(esc("D:\\Astro\\Ha.fits"), "\"D:\\\\Astro\\\\Ha.fits\"");
        // a literal backslash followed by n must not turn into a newline
        assert_eq!(esc("\\n"), "\"\\\\n\"");
    }

    #[test]
    fn control_chars() {
        assert_eq!(esc("a\tb\r"), "\"a\\tb\\r\"");
        assert_eq!(esc("\u{1}"), "\"\\u0001\"");
    }

    #[test]
    fn length_is_in_chars() {
        let s = parse_session("a.csv", "file,type,exp,gain\nx.fits,light,zß,100\n");
        let d = Diagnostic::from_parse_error(&s.errors[0]);
        let j = render(&[d], &s);
        assert!(j.contains("\"length\": 2"), "{}", j);
    }
}
