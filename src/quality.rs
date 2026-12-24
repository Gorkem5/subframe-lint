use std::collections::HashMap;

use crate::diag::Diagnostic;
use crate::frame::{Frame, FrameType};
use crate::lint::{Limits, error, frames_of, median, warn};
use crate::parse::Session;

/// groups lights by filter, and by target too when the list has more than one target
/// (mosaic panels, two objects in one session). the string is the name used in messages
fn by_filter<'a>(lights: &[&'a Frame]) -> Vec<(String, Vec<&'a Frame>)> {
    let mut targets: Vec<String> = Vec::new();
    for l in lights {
        let t = l.target.to_ascii_lowercase();
        if !t.is_empty() && !targets.contains(&t) {
            targets.push(t);
        }
    }
    let multi = targets.len() > 1;

    let mut groups: Vec<(String, Vec<&Frame>)> = Vec::new();
    let mut keys: Vec<(String, String)> = Vec::new();
    for l in lights {
        let tkey = if multi {
            l.target.to_ascii_lowercase()
        } else {
            String::new()
        };
        let fkey = l.filter.to_ascii_lowercase();
        match keys.iter().position(|(t, f)| *t == tkey && *f == fkey) {
            Some(i) => groups[i].1.push(l),
            None => {
                let name = if multi {
                    format!(
                        "{} on {}",
                        label(&l.filter),
                        if l.target.is_empty() {
                            "(no target)"
                        } else {
                            &l.target
                        }
                    )
                } else {
                    l.filter.clone()
                };
                keys.push((tkey, fkey));
                groups.push((name, vec![*l]));
            }
        }
    }
    groups
}

/// split frames into nights: a new night starts when there is a gap bigger than new_night_gap.
/// frames without a timestamp all end up together in the last bucket
fn nights<'a>(frames: &[&'a Frame], lim: &Limits) -> Vec<Vec<&'a Frame>> {
    let mut timed: Vec<&Frame> = frames
        .iter()
        .copied()
        .filter(|f| f.time.is_some())
        .collect();
    timed.sort_by_key(|f| f.time.unwrap());
    let mut out: Vec<Vec<&Frame>> = Vec::new();
    let mut last_end = 0.0;
    for f in timed {
        let t = f.time.unwrap() as f64;
        match out.last_mut() {
            Some(cur) if t - last_end <= lim.new_night_gap => cur.push(f),
            _ => out.push(vec![f]),
        }
        last_end = t + f.exp;
    }
    let untimed: Vec<&Frame> = frames
        .iter()
        .copied()
        .filter(|f| f.time.is_none())
        .collect();
    if !untimed.is_empty() {
        out.push(untimed);
    }
    out
}

fn label(filter: &str) -> String {
    if filter.is_empty() {
        "(no filter)".to_string()
    } else {
        filter.to_string()
    }
}

pub fn check_lights(session: &Session, lim: &Limits, out: &mut Vec<Diagnostic>) {
    let lights = frames_of(session, FrameType::Light);
    let groups = by_filter(&lights);

    for (filter, frames) in &groups {
        check_count(filter, frames, lim, out);
        check_mixed_settings(filter, frames, out);
        for night in nights(frames, lim) {
            check_outliers(filter, &night, lim, out);
            check_temp_spread(filter, &night, lim, out);
        }
    }
    check_gaps(&lights, lim, out);
    check_duplicates(session, out);
}

fn check_count(filter: &str, frames: &[&Frame], lim: &Limits, out: &mut Vec<Diagnostic>) {
    if frames.len() < lim.min_lights {
        let mut d = warn(
            "W307",
            "few-lights",
            frames[0],
            "file",
            format!(
                "only {} light frames for filter {}",
                frames.len(),
                label(filter)
            ),
        );
        d.label = "first one".to_string();
        d.notes.push(format!(
            "stacking rejection works better with at least {} subs",
            lim.min_lights
        ));
        out.push(d);
    }
}

fn check_mixed_settings(filter: &str, frames: &[&Frame], out: &mut Vec<Diagnostic>) {
    // most common gain/offset pair is the "normal" one
    let mut counts: HashMap<(i32, i32), usize> = HashMap::new();
    for f in frames {
        *counts.entry((f.gain, f.offset)).or_insert(0) += 1;
    }
    if counts.len() < 2 {
        return;
    }
    let mut best = counts.iter().collect::<Vec<_>>();
    // ties: lowest gain wins so the output is stable
    best.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    let (gain, offset) = *best[0].0;

    let odd: Vec<&&Frame> = frames
        .iter()
        .filter(|f| (f.gain, f.offset) != (gain, offset))
        .collect();
    let mut d = error(
        "E305",
        "mixed-gain",
        odd[0],
        "gain",
        format!(
            "{} {} lights have a different gain/offset than the rest (gain {} offset {})",
            odd.len(),
            label(filter),
            gain,
            offset
        ),
    );
    d.label = format!("gain {} offset {}", odd[0].gain, odd[0].offset);
    d.notes.push(
        "subs with different gain have different read noise and can't share one master dark"
            .to_string(),
    );
    d.help = Some("stack them separately or drop them".to_string());
    out.push(d);
}

fn check_outliers(filter: &str, frames: &[&Frame], lim: &Limits, out: &mut Vec<Diagnostic>) {
    let hfrs: Vec<f64> = frames.iter().filter_map(|f| f.hfr).collect();
    let stars: Vec<f64> = frames
        .iter()
        .filter_map(|f| f.stars.map(|s| s as f64))
        .collect();
    // not enough data to know what normal is
    if hfrs.len() < 5 && stars.len() < 5 {
        return;
    }
    let mh = median(&hfrs);
    let ms = median(&stars);

    for f in frames {
        let mut why = Vec::new();
        let mut col = "hfr";
        if let Some(h) = f.hfr {
            if hfrs.len() >= 5 && h > mh * lim.hfr_factor {
                why.push(format!("HFR {:.2} vs median {:.2}", h, mh));
            }
        }
        if let Some(s) = f.stars {
            if stars.len() >= 5 && (s as f64) < ms * lim.stars_ratio {
                // point at the stars column only when hfr is fine
                if why.is_empty() {
                    col = "stars";
                }
                why.push(format!("{} stars vs median {:.0}", s, ms));
            }
        }
        if why.is_empty() {
            continue;
        }
        let mut d = warn(
            "W301",
            "outlier-sub",
            f,
            col,
            format!("{} sub looks bad: {}", label(filter), why.join(", ")),
        );
        d.label = "probably clouds, wind or a focus slip".to_string();
        d.help = Some("reject it before stacking or let sigma clipping eat it".to_string());
        out.push(d);
    }
}

fn check_temp_spread(filter: &str, frames: &[&Frame], lim: &Limits, out: &mut Vec<Diagnostic>) {
    // compare within the same exposure, that is what the darks are matched on
    let mut by_exp: Vec<(i64, Vec<&&Frame>)> = Vec::new();
    for f in frames {
        let k = (f.exp * 1000.0).round() as i64;
        match by_exp.iter_mut().find(|(e, _)| *e == k) {
            Some((_, v)) => v.push(f),
            None => by_exp.push((k, vec![f])),
        }
    }
    for (_, group) in by_exp {
        let temps: Vec<(f64, &&Frame)> = group
            .iter()
            .filter_map(|f| f.temp.map(|t| (t, *f)))
            .collect();
        if temps.len() < 2 {
            continue;
        }
        let lo = temps.iter().map(|t| t.0).fold(f64::MAX, f64::min);
        let hi_f = temps
            .iter()
            .max_by(|a, b| a.0.partial_cmp(&b.0).unwrap())
            .unwrap();
        let spread = hi_f.0 - lo;
        if spread > lim.temp_spread {
            let mut d = warn(
                "W302",
                "temp-drift",
                hi_f.1,
                "temp",
                format!(
                    "sensor temperature drifts by {:.1}°C across {} {} lights",
                    spread,
                    label(filter),
                    fmt_s(hi_f.1.exp)
                ),
            );
            d.label = format!("warmest sub, {:.1}°C", hi_f.0);
            d.notes.push(format!(
                "coldest sub is at {:.1}°C, one master dark can't fit both ends",
                lo
            ));
            d.help = Some("check the cooler is keeping the setpoint (on warm nights the delta-T limit gets hit)".to_string());
            out.push(d);
        }
    }
}

fn fmt_s(e: f64) -> String {
    format!("{}s", e)
}

/// the time column is taken as the exposure start (that's what NINA writes)
fn check_gaps(lights: &[&Frame], lim: &Limits, out: &mut Vec<Diagnostic>) {
    let mut timed: Vec<&&Frame> = lights.iter().filter(|f| f.time.is_some()).collect();
    timed.sort_by_key(|f| f.time.unwrap());

    for w in timed.windows(2) {
        let (a, b) = (w[0], w[1]);
        let gap = (b.time.unwrap() - a.time.unwrap()) as f64 - a.exp;
        if gap > lim.new_night_gap {
            // that's just the next night
            continue;
        }
        if !a.target.eq_ignore_ascii_case(&b.target) {
            // slewed to another target, a pause is expected
            continue;
        }
        let limit = (a.exp * lim.gap_factor).max(lim.gap_min_secs);
        if gap > limit {
            let mut d = warn(
                "W303",
                "time-gap",
                b,
                "time",
                format!("{} minute gap before this frame", (gap / 60.0).round()),
            );
            d.label = "previous light ended earlier".to_string();
            d.notes.push(format!(
                "frame on line {} ends {:.0} minutes before this one starts",
                a.line,
                gap / 60.0
            ));
            d.help = Some("clouds, a meridian flip or a guiding loss? subs after the gap may need different framing/rotation".to_string());
            out.push(d);
        }
    }
}

// TODO: normalise path separators and case before comparing
fn check_duplicates(session: &Session, out: &mut Vec<Diagnostic>) {
    let mut seen: HashMap<&str, usize> = HashMap::new();
    for f in &session.frames {
        match seen.get(f.file.as_str()) {
            Some(first) => {
                let mut d = warn(
                    "W304",
                    "duplicate-file",
                    f,
                    "file",
                    format!("`{}` is listed twice", f.file),
                );
                d.label = format!("already on line {}", first);
                d.help =
                    Some("stacking the same frame twice biases the average towards it".to_string());
                out.push(d);
            }
            None => {
                seen.insert(&f.file, f.line);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse_session;

    const HDR: &str = "file,type,filter,exp,gain,offset,temp,bin,time,hfr,stars\n";

    fn lights(n: usize, filter: &str, hfr: f64, stars: u32) -> String {
        let mut s = String::new();
        for i in 0..n {
            s.push_str(&format!(
                "{filter}_{i}.fits,light,{filter},300,120,40,-10,1,2026-10-03T2{}:{:02}:00,{hfr},{stars}\n",
                i / 10,
                (i % 10) * 5
            ));
        }
        s
    }

    fn run(body: &str) -> Vec<Diagnostic> {
        let s = parse_session("t.csv", &format!("{}{}", HDR, body));
        assert!(s.errors.is_empty(), "{:?}", s.errors);
        let mut out = Vec::new();
        check_lights(&s, &Limits::default(), &mut out);
        out
    }

    #[test]
    fn clean_set() {
        assert!(run(&lights(12, "Ha", 2.4, 1800)).is_empty());
    }

    #[test]
    fn outlier_by_hfr() {
        let mut body = lights(12, "Ha", 2.4, 1800);
        body = body.replacen(",2.4,1800", ",5.9,1750", 1);
        let d = run(&body);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].code, "W301");
        assert!(d[0].message.contains("HFR 5.90"));
    }

    #[test]
    fn outlier_by_star_count() {
        let mut body = lights(12, "Ha", 2.4, 1800);
        body = body.replacen(",2.4,1800", ",2.5,400", 1);
        let d = run(&body);
        assert_eq!(d.len(), 1);
        assert!(d[0].message.contains("400 stars"));
    }

    #[test]
    fn few_lights() {
        let d = run(&lights(4, "Ha", 2.4, 1800));
        assert_eq!(d[0].code, "W307");
    }

    #[test]
    fn mixed_gain() {
        let mut body = lights(12, "Ha", 2.4, 1800);
        body = body.replacen(",300,120,40,", ",300,100,40,", 1);
        let d = run(&body);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].code, "E305");
        assert!(d[0].message.contains("gain 120"));
    }

    #[test]
    fn temp_drift() {
        let mut body = String::new();
        for i in 0..12 {
            body.push_str(&format!(
                "SII_{i}.fits,light,SII,600,120,40,{},1,2026-10-08T2{}:{:02}:00,2.5,1500\n",
                -8.0 + i as f64 * 0.8,
                i / 4,
                (i % 4) * 11
            ));
        }
        let d = run(&body);
        assert!(
            d.iter().any(|d| d.code == "W302"),
            "{:?}",
            d.iter().map(|d| d.code).collect::<Vec<_>>()
        );
    }

    #[test]
    fn gap_inside_a_night() {
        let mut body = lights(6, "Ha", 2.4, 1800);
        body.push_str("Ha_late.fits,light,Ha,300,120,40,-10,1,2026-10-03T23:30:00,2.4,1800\n");
        let d = run(&body);
        assert!(d.iter().any(|d| d.code == "W303"));
    }

    #[test]
    fn targets_are_counted_separately() {
        // 12 lights of M31 and 4 of M33 in the same filter
        let mut body = String::new();
        for i in 0..12 {
            body.push_str(&format!(
                "m31_{i}.fits,light,L,300,120,40,-10,1,2026-10-03T20:{:02}:00,2.4,1800,M31\n",
                i * 5
            ));
        }
        for i in 0..4 {
            body.push_str(&format!(
                "m33_{i}.fits,light,L,300,120,40,-10,1,2026-10-03T22:{:02}:00,2.4,1800,M33\n",
                i * 5
            ));
        }
        let s = parse_session(
            "t.csv",
            &format!("{}{}", HDR.trim_end().to_string() + ",target\n", body),
        );
        assert!(s.errors.is_empty(), "{:?}", s.errors);
        let mut out = Vec::new();
        check_lights(&s, &Limits::default(), &mut out);
        let few: Vec<_> = out.iter().filter(|d| d.code == "W307").collect();
        assert_eq!(few.len(), 1);
        assert!(few[0].message.contains("L on M33"), "{}", few[0].message);
    }

    #[test]
    fn single_target_keeps_plain_names() {
        let d = run(&lights(4, "Ha", 2.4, 1800));
        assert!(d[0].message.ends_with("filter Ha"), "{}", d[0].message);
    }

    #[test]
    fn next_night_is_not_a_gap() {
        let mut body = lights(6, "Ha", 2.4, 1800);
        body.push_str("Ha_n2.fits,light,Ha,300,120,40,-10,1,2026-10-04T20:00:00,2.4,1800\n");
        assert!(run(&body).iter().all(|d| d.code != "W303"));
    }

    #[test]
    fn bad_seeing_night_is_not_all_outliers() {
        let mut body = lights(10, "Ha", 2.0, 1800);
        for i in 0..10 {
            body.push_str(&format!(
                "Ha_n2_{i}.fits,light,Ha,300,120,40,-5,1,2026-10-04T20:{:02}:00,4.0,1800\n",
                i * 5
            ));
        }
        // 20 lights, two nights, nothing wrong with either of them on its own
        let d = run(&body);
        assert!(
            d.is_empty(),
            "{:?}",
            d.iter().map(|d| d.code).collect::<Vec<_>>()
        );
    }

    #[test]
    fn duplicate_file() {
        let mut body = lights(12, "Ha", 2.4, 1800);
        let line = body.lines().nth(2).unwrap().to_string();
        body.push_str(&line);
        body.push('\n');
        let d = run(&body);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].code, "W304");
    }
}
