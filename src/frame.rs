use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FrameType {
    Light,
    Dark,
    Flat,
    Bias,
    DarkFlat,
}

impl FrameType {
    pub fn parse(s: &str) -> Option<FrameType> {
        match s.to_ascii_lowercase().as_str() {
            "light" => Some(FrameType::Light),
            "dark" => Some(FrameType::Dark),
            "flat" => Some(FrameType::Flat),
            "bias" | "offset" => Some(FrameType::Bias),
            "darkflat" | "dark_flat" | "flatdark" => Some(FrameType::DarkFlat),
            _ => None,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            FrameType::Light => "light",
            FrameType::Dark => "dark",
            FrameType::Flat => "flat",
            FrameType::Bias => "bias",
            FrameType::DarkFlat => "darkflat",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Frame {
    /// 1-based line number in the csv
    pub line: usize,
    pub file: String,
    pub kind: FrameType,
    pub filter: String,
    pub exp: f64,
    pub gain: i32,
    pub offset: i32,
    pub temp: Option<f64>,
    pub bin: u8,
    /// seconds since unix epoch (UTC, we don't care about timezones here)
    pub time: Option<i64>,
    pub target: String,
    pub hfr: Option<f64>,
    pub stars: Option<u32>,
    pub rot: Option<f64>,
    pub adu: Option<f64>,
    /// column name -> (byte start, byte len) in the source line
    pub spans: HashMap<String, (usize, usize)>,
}

impl Frame {
    /// span of a column, falls back to the whole line start if the column is missing
    pub fn span(&self, col: &str) -> (usize, usize) {
        self.spans.get(col).copied().unwrap_or((0, 1))
    }
}

/// days since 1970-01-01 for a civil date (Howard Hinnant's algorithm)
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// accepts `2026-10-03T20:05:00`, `2026-10-03 20:05:00` and an optional trailing Z
pub fn parse_time(s: &str) -> Option<i64> {
    let s = s.trim().trim_end_matches('Z');
    let (date, time) = s.split_once(|c| c == 'T' || c == ' ')?;
    let mut d = date.split('-');
    let y: i64 = d.next()?.parse().ok()?;
    let m: i64 = d.next()?.parse().ok()?;
    let day: i64 = d.next()?.parse().ok()?;
    if d.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&day) {
        return None;
    }
    let mut t = time.split(':');
    let hh: i64 = t.next()?.parse().ok()?;
    let mm: i64 = t.next()?.parse().ok()?;
    let ss: i64 = match t.next() {
        Some(x) => x.split('.').next()?.parse().ok()?,
        None => 0,
    };
    if hh > 23 || mm > 59 || ss > 60 {
        return None;
    }
    Some(days_from_civil(y, m, day) * 86400 + hh * 3600 + mm * 60 + ss)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epoch() {
        assert_eq!(parse_time("1970-01-01T00:00:00"), Some(0));
        assert_eq!(parse_time("1970-01-02 00:00:10Z"), Some(86410));
    }

    #[test]
    fn across_midnight() {
        let a = parse_time("2026-10-03T23:59:00").unwrap();
        let b = parse_time("2026-10-04T00:01:00").unwrap();
        assert_eq!(b - a, 120);
    }

    #[test]
    fn bad_times() {
        assert_eq!(parse_time("tonight"), None);
        assert_eq!(parse_time("2026-13-01T00:00:00"), None);
        assert_eq!(parse_time("2026-10-03T25:00:00"), None);
    }

    #[test]
    fn types() {
        assert_eq!(FrameType::parse("Light"), Some(FrameType::Light));
        assert_eq!(FrameType::parse("offset"), Some(FrameType::Bias));
        assert_eq!(FrameType::parse("sky"), None);
    }
}
