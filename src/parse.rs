use std::collections::HashMap;

use crate::frame::{Frame, FrameType, parse_time};

#[derive(Debug, Clone)]
pub struct ParseError {
    pub line: usize,
    /// byte offset into the line
    pub col: usize,
    pub len: usize,
    pub msg: String,
}

#[derive(Debug, Default)]
pub struct Session {
    pub path: String,
    /// raw text lines, index 0 is line 1
    pub lines: Vec<String>,
    pub frames: Vec<Frame>,
    pub errors: Vec<ParseError>,
}

struct Field {
    text: String,
    span: (usize, usize),
}

fn field(raw: &str, start: usize) -> Field {
    // Measure the source before removing quotes, which can change the byte length.
    let padding = |c: char| c == '"' || c.is_whitespace();
    let rest = raw.trim_start_matches(padding);
    let value = rest.trim_end_matches(padding);
    let span = if value.is_empty() {
        (start, raw.chars().next().map_or(1, char::len_utf8))
    } else {
        (start + raw.len() - rest.len(), value.len())
    };
    Field {
        text: value.replace('"', ""),
        span,
    }
}

fn split_fields(line: &str) -> Vec<Field> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut in_q = false;
    for (i, c) in line.char_indices() {
        match c {
            '"' => in_q = !in_q,
            ',' if !in_q => {
                out.push(field(&line[start..i], start));
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(field(&line[start..], start));
    out
}

const REQUIRED: [&str; 4] = ["file", "type", "exp", "gain"];

pub fn parse_session(path: &str, text: &str) -> Session {
    // excel likes to put a BOM in front of the header
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut s = Session {
        path: path.to_string(),
        lines: text.lines().map(|l| l.to_string()).collect(),
        ..Default::default()
    };

    let mut cols: Option<HashMap<String, usize>> = None;

    for (idx, line) in s.lines.clone().iter().enumerate() {
        let lineno = idx + 1;
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let fields = split_fields(line);

        let cmap = match &cols {
            None => {
                // first real line is the header
                let mut m = HashMap::new();
                for (i, field) in fields.iter().enumerate() {
                    let name = &field.text;
                    if m.insert(name.to_ascii_lowercase(), i).is_some() {
                        s.errors.push(ParseError {
                            line: lineno,
                            col: field.span.0,
                            len: field.span.1,
                            msg: format!("duplicate column `{}` in header", name),
                        });
                    }
                }
                for r in REQUIRED {
                    if !m.contains_key(r) {
                        s.errors.push(ParseError {
                            line: lineno,
                            col: 0,
                            len: line.len(),
                            msg: format!("header is missing required column `{}`", r),
                        });
                    }
                }
                cols = Some(m);
                continue;
            }
            Some(m) => m,
        };

        // header was broken, no point in parsing rows
        if REQUIRED.iter().any(|r| !cmap.contains_key(*r)) {
            break;
        }

        match parse_row(lineno, &fields, cmap, line.len()) {
            Ok(f) => s.frames.push(f),
            Err(mut es) => s.errors.append(&mut es),
        }
    }

    if cols.is_none() {
        s.errors.push(ParseError {
            line: 1,
            col: 0,
            len: 1,
            msg: "no header row found".to_string(),
        });
    }
    s
}

fn parse_row(
    line: usize,
    fields: &[Field],
    cmap: &HashMap<String, usize>,
    line_len: usize,
) -> Result<Frame, Vec<ParseError>> {
    let mut errs = Vec::new();
    let mut spans = HashMap::new();
    for (name, &i) in cmap {
        if let Some(field) = fields.get(i) {
            spans.insert(name.clone(), field.span);
        }
    }

    let get = |name: &str| -> &str {
        cmap.get(name)
            .and_then(|&i| fields.get(i))
            .map(|field| field.text.as_str())
            .unwrap_or("")
    };

    let mut err = |col: &str, msg: String| {
        let (c, l) = spans.get(col).copied().unwrap_or((0, line_len));
        errs.push(ParseError {
            line,
            col: c,
            len: l,
            msg,
        });
    };

    if fields.len() < cmap.len() {
        err(
            "file",
            format!("expected {} fields, found {}", cmap.len(), fields.len()),
        );
    }

    let kind = match FrameType::parse(get("type")) {
        Some(k) => k,
        None => {
            err("type", format!("unknown frame type `{}`", get("type")));
            FrameType::Light
        }
    };

    let exp = match get("exp").parse::<f64>() {
        Ok(v) if v >= 0.0 => v,
        _ => {
            err("exp", format!("bad exposure `{}`", get("exp")));
            0.0
        }
    };
    let gain = get("gain").parse::<i32>().unwrap_or_else(|_| {
        err("gain", format!("bad gain `{}`", get("gain")));
        0
    });
    // offset is optional, missing means 0
    let offset = if get("offset").is_empty() {
        0
    } else {
        get("offset").parse::<i32>().unwrap_or_else(|_| {
            err("offset", format!("bad offset `{}`", get("offset")));
            0
        })
    };

    let temp = opt_f64(get("temp"), "temp", &mut err);
    let hfr = opt_f64(get("hfr"), "hfr", &mut err);
    let rot = opt_f64(get("rot"), "rot", &mut err);
    let adu = opt_f64(get("adu"), "adu", &mut err);

    let stars = if get("stars").is_empty() {
        None
    } else {
        match get("stars").parse::<u32>() {
            Ok(v) => Some(v),
            Err(_) => {
                err("stars", format!("bad star count `{}`", get("stars")));
                None
            }
        }
    };

    let bin = if get("bin").is_empty() {
        1
    } else {
        get("bin").parse::<u8>().unwrap_or_else(|_| {
            err("bin", format!("bad binning `{}`", get("bin")));
            1
        })
    };

    let time = if get("time").is_empty() {
        None
    } else {
        let t = parse_time(get("time"));
        if t.is_none() {
            err("time", format!("can't read timestamp `{}`", get("time")));
        }
        t
    };

    if get("file").is_empty() {
        err("file", "empty file name".to_string());
    }

    if !errs.is_empty() {
        return Err(errs);
    }

    Ok(Frame {
        line,
        file: get("file").to_string(),
        kind,
        filter: get("filter").to_string(),
        exp,
        gain,
        offset,
        temp,
        bin,
        time,
        target: get("target").to_string(),
        hfr,
        stars,
        rot,
        adu,
        spans,
    })
}

fn opt_f64(text: &str, col: &str, err: &mut impl FnMut(&str, String)) -> Option<f64> {
    if text.is_empty() {
        return None;
    }
    match text.parse::<f64>() {
        Ok(v) => Some(v),
        Err(_) => {
            err(col, format!("bad number `{}` in column {}", text, col));
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HDR: &str = "file,type,filter,exp,gain,offset,temp,bin,time\n";

    #[test]
    fn parses_basic_rows() {
        let txt = format!(
            "{}a.fits,light,Ha,300,120,40,-10.1,1,2026-10-03T20:05:00\nb.fits,dark,,300,120,40,-10,1,2026-10-03T21:00:00\n",
            HDR
        );
        let s = parse_session("t.csv", &txt);
        assert!(s.errors.is_empty(), "{:?}", s.errors);
        assert_eq!(s.frames.len(), 2);
        assert_eq!(s.frames[0].filter, "Ha");
        assert_eq!(s.frames[0].line, 2);
        assert_eq!(s.frames[1].kind, FrameType::Dark);
        assert_eq!(s.frames[1].filter, "");
    }

    #[test]
    fn comments_and_blank_lines() {
        let txt = format!("# hello\n\n{}a.fits,light,Ha,300,120,40,-10.1,1,\n", HDR);
        let s = parse_session("t.csv", &txt);
        assert!(s.errors.is_empty());
        assert_eq!(s.frames[0].line, 4);
        assert!(s.frames[0].time.is_none());
    }

    #[test]
    fn bad_rows_report_column() {
        let txt = format!("{}a.fits,light,Ha,abc,120,40,-10.1,1,\n", HDR);
        let s = parse_session("t.csv", &txt);
        assert_eq!(s.errors.len(), 1);
        let e = &s.errors[0];
        assert_eq!(e.line, 2);
        assert_eq!(&s.lines[1][e.col..e.col + e.len], "abc");
    }

    #[test]
    fn missing_required_column() {
        let s = parse_session("t.csv", "file,type,exp\na.fits,light,1\n");
        assert!(s.frames.is_empty());
        assert!(s.errors[0].msg.contains("gain"));
    }

    #[test]
    fn bom_and_crlf() {
        let txt = "\u{feff}file,type,filter,exp,gain,offset,temp,bin,time\r\na.fits,light,Ha,300,120,40,-10.1,1,\r\n";
        let s = parse_session("t.csv", txt);
        assert!(s.errors.is_empty(), "{:?}", s.errors);
        assert_eq!(s.frames.len(), 1);
    }

    #[test]
    fn short_row() {
        let txt = format!("{}a.fits,light,Ha\n", HDR);
        let s = parse_session("t.csv", &txt);
        assert!(!s.errors.is_empty());
        assert!(s.frames.is_empty());
        assert!(s.errors[0].msg.contains("expected 9 fields"));
    }

    #[test]
    fn duplicate_header_column() {
        let s = parse_session("t.csv", "file,type,exp,gain,exp\na.fits,light,1,100,1\n");
        assert!(s.errors.iter().any(|e| e.msg.contains("duplicate column")));
    }

    #[test]
    fn quoted_fields() {
        let f = split_fields("\"a,b.fits\",light");
        assert_eq!(f.len(), 2);
        assert_eq!(f[0].text, "a,b.fits");
    }

    #[test]
    fn frame_spans_select_the_values_inside_quotes() {
        let s = parse_session(
            "t.csv",
            "file,type,exp,gain\n\"a,b.fits\", light ,\"120\",100\n",
        );
        assert!(s.errors.is_empty());
        let frame = &s.frames[0];
        assert_eq!(frame.file, "a,b.fits");
        for (name, value) in [
            ("file", "a,b.fits"),
            ("type", "light"),
            ("exp", "120"),
            ("gain", "100"),
        ] {
            let (start, len) = frame.span(name);
            assert_eq!(&s.lines[1][start..start + len], value);
        }
    }

    #[test]
    fn quoted_errors_keep_source_byte_offsets() {
        let s = parse_session(
            "t.csv",
            "file,type,exp,gain,filter, \"filter\"\n\"råw,ø.fits\",light,  \" zß \"  ,\"\",Ha,Ha\n",
        );
        let fields: Vec<_> = s
            .errors
            .iter()
            .map(|e| &s.lines[e.line - 1][e.col..e.col + e.len])
            .collect();
        assert_eq!(fields, ["filter", "zß", "\""]);
    }
}
