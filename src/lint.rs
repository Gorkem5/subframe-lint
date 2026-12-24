use crate::diag::{Diagnostic, Severity};
use crate::frame::{Frame, FrameType};
use crate::parse::Session;

/// thresholds, will come from a config file at some point
#[derive(Debug, Clone)]
pub struct Limits {
    pub dark_temp_tol: f64,
    pub min_darks: usize,
    pub min_flats: usize,
    pub min_bias: usize,
    /// degrees
    pub flat_rot_tol: f64,
    /// fractions of full scale (65535)
    pub flat_adu_min: f64,
    pub flat_adu_max: f64,
    /// ADU at saturation, 65535 for 16-bit scaled data
    pub adu_full_scale: f64,
    pub min_lights: usize,
    /// sub is flagged when hfr > median * this
    pub hfr_factor: f64,
    /// ... or when star count < median * this
    pub stars_ratio: f64,
    /// degrees C, max-min within one filter + exposure
    pub temp_spread: f64,
    /// a gap is "long" when longer than exposure * gap_factor (and gap_min_secs)
    pub gap_factor: f64,
    pub gap_min_secs: f64,
    /// bigger gaps than this are a different night, not a problem
    pub new_night_gap: f64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            dark_temp_tol: 2.0,
            min_darks: 15,
            min_flats: 15,
            min_bias: 20,
            flat_rot_tol: 2.0,
            flat_adu_min: 0.20,
            flat_adu_max: 0.70,
            adu_full_scale: 65535.0,
            min_lights: 10,
            hfr_factor: 1.5,
            stars_ratio: 0.6,
            temp_spread: 3.0,
            gap_factor: 4.0,
            gap_min_secs: 900.0,
            new_night_gap: 6.0 * 3600.0,
        }
    }
}

pub fn run(session: &Session, lim: &Limits) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    crate::calib::check_darks(session, lim, &mut out);
    crate::calib::check_flats(session, lim, &mut out);
    crate::calib::check_bias(session, lim, &mut out);
    crate::quality::check_lights(session, lim, &mut out);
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

pub fn warn(
    code: &'static str,
    name: &'static str,
    f: &Frame,
    col: &str,
    message: String,
) -> Diagnostic {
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

pub fn error(
    code: &'static str,
    name: &'static str,
    f: &Frame,
    col: &str,
    message: String,
) -> Diagnostic {
    let mut d = warn(code, name, f, col, message);
    d.severity = Severity::Error;
    d
}

#[cfg(test)]
pub mod testutil {
    use crate::parse::{Session, parse_session};

    /// builds a csv with `n` rows of the same kind, bumping the file name
    pub fn rows(
        kind: &str,
        n: usize,
        filter: &str,
        exp: f64,
        gain: i32,
        off: i32,
        temp: f64,
        bin: u8,
    ) -> String {
        let mut s = String::new();
        for i in 0..n {
            s.push_str(&format!(
                "{kind}_{i}.fits,{kind},{filter},{exp},{gain},{off},{temp},{bin},2026-10-03T20:{:02}:00\n",
                i % 60
            ));
        }
        s
    }

    /// same but with rot and adu columns, use with session_full
    pub fn frows(kind: &str, n: usize, filter: &str, exp: f64, rot: f64, adu: i32) -> String {
        let mut s = String::new();
        for i in 0..n {
            s.push_str(&format!(
                "{kind}_{filter}_{i}.fits,{kind},{filter},{exp},120,40,-10,1,2026-10-03T20:{:02}:00,{rot},{adu}\n",
                i % 60
            ));
        }
        s
    }

    pub fn session_full(body: &str) -> Session {
        let txt = format!(
            "file,type,filter,exp,gain,offset,temp,bin,time,rot,adu\n{}",
            body
        );
        let s = parse_session("t.csv", &txt);
        assert!(s.errors.is_empty(), "{:?}", s.errors);
        s
    }

    pub fn session(body: &str) -> Session {
        let txt = format!("file,type,filter,exp,gain,offset,temp,bin,time\n{}", body);
        let s = parse_session("t.csv", &txt);
        assert!(s.errors.is_empty(), "{:?}", s.errors);
        s
    }
}
