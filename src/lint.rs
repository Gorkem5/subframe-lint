use crate::diag::{Diagnostic, Severity};
use crate::frame::{Frame, FrameType};
use crate::parse::Session;

/// thresholds, will come from a config file at some point
#[derive(Debug, Clone)]
pub struct Limits {
    pub dark_temp_tol: f64,
    pub min_darks: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            dark_temp_tol: 2.0,
            min_darks: 15,
        }
    }
}

pub fn run(session: &Session, lim: &Limits) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    crate::calib::check_darks(session, lim, &mut out);
    out.sort_by_key(|d| d.line);
    out
}

pub fn median(v: &[f64]) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    if s.is_empty() {
        return 0.0;
    }
    let n = s.len();
    if n % 2 == 1 {
        s[n / 2]
    } else {
        (s[n / 2 - 1] + s[n / 2]) / 2.0
    }
}

pub fn frames_of<'a>(session: &'a Session, kind: FrameType) -> Vec<&'a Frame> {
    session.frames.iter().filter(|f| f.kind == kind).collect()
}

pub fn warn(code: &'static str, name: &'static str, f: &Frame, col: &str, message: String) -> Diagnostic {
    let (c, l) = f.span(col);
    Diagnostic {
        code,
        name,
        severity: Severity::Warning,
        message,
        line: f.line,
        col: c,
        len: l,
        label: String::new(),
        notes: vec![],
        help: None,
    }
}

pub fn error(code: &'static str, name: &'static str, f: &Frame, col: &str, message: String) -> Diagnostic {
    let mut d = warn(code, name, f, col, message);
    d.severity = Severity::Error;
    d
}

#[cfg(test)]
pub mod testutil {
    use crate::parse::{parse_session, Session};

    /// builds a csv with `n` rows of the same kind, bumping the file name
    pub fn rows(kind: &str, n: usize, filter: &str, exp: f64, gain: i32, off: i32, temp: f64, bin: u8) -> String {
        let mut s = String::new();
        for i in 0..n {
            s.push_str(&format!(
                "{kind}_{i}.fits,{kind},{filter},{exp},{gain},{off},{temp},{bin},2026-10-03T20:{:02}:00\n",
                i % 60
            ));
        }
        s
    }

    pub fn session(body: &str) -> Session {
        let txt = format!("file,type,filter,exp,gain,offset,temp,bin,time\n{}", body);
        let s = parse_session("t.csv", &txt);
        assert!(s.errors.is_empty(), "{:?}", s.errors);
        s
    }
}
