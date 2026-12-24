use crate::diag::Diagnostic;
use crate::frame::{Frame, FrameType};
use crate::lint::{error, frames_of, median, warn, Limits};
use crate::parse::Session;

fn same_exp(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.001
}

fn fmt_exp(e: f64) -> String {
    if e.fract() == 0.0 {
        format!("{}s", e as i64)
    } else {
        format!("{}s", e)
    }
}

type Key = (i64, i32, i32, u8);

fn key(f: &Frame) -> Key {
    ((f.exp * 1000.0).round() as i64, f.gain, f.offset, f.bin)
}

fn describe(f: &Frame) -> String {
    format!("{}, gain {}, offset {}, bin {}", fmt_exp(f.exp), f.gain, f.offset, f.bin)
}

pub fn check_darks(session: &Session, lim: &Limits, out: &mut Vec<Diagnostic>) {
    let lights = frames_of(session, FrameType::Light);
    let darks = frames_of(session, FrameType::Dark);

    // group lights by their exposure settings, keep first-seen order
    let mut groups: Vec<(Key, Vec<&Frame>)> = Vec::new();
    for l in &lights {
        let k = key(l);
        match groups.iter_mut().find(|(gk, _)| *gk == k) {
            Some((_, v)) => v.push(l),
            None => groups.push((k, vec![*l])),
        }
    }

    for (k, group) in &groups {
        let first = group[0];
        let matching: Vec<&&Frame> = darks.iter().filter(|d| key(d) == *k).collect();

        if matching.is_empty() {
            let mut d = error(
                "E101",
                "missing-darks",
                first,
                "exp",
                format!("no darks match {} light frames at {}", group.len(), describe(first)),
            );
            d.label = format!("{} lights like this", group.len());

            // see if there are near misses so the message can say something useful
            let same_exp_darks: Vec<&&Frame> = darks.iter().filter(|x| same_exp(x.exp, first.exp)).collect();
            let same_gain_darks: Vec<&&Frame> = darks
                .iter()
                .filter(|x| x.gain == first.gain && x.offset == first.offset && x.bin == first.bin)
                .collect();
            if darks.is_empty() {
                d.notes.push("there are no dark frames in the list at all".to_string());
            } else if !same_gain_darks.is_empty() {
                let mut exps: Vec<f64> = same_gain_darks.iter().map(|x| x.exp).collect();
                exps.sort_by(|a, b| a.partial_cmp(b).unwrap());
                exps.dedup_by(|a, b| same_exp(*a, *b));
                let list: Vec<String> = exps.iter().map(|e| fmt_exp(*e)).collect();
                d.notes.push(format!(
                    "darks with gain {} offset {} exist, but only at {}",
                    first.gain,
                    first.offset,
                    list.join(", ")
                ));
            } else if !same_exp_darks.is_empty() {
                let x = same_exp_darks[0];
                d.notes.push(format!(
                    "darks at {} exist, but with {} (line {})",
                    fmt_exp(first.exp),
                    describe(x).replace(&fmt_exp(x.exp), "").trim_start_matches(", "),
                    x.line
                ));
            }
            let temps: Vec<f64> = group.iter().filter_map(|f| f.temp).collect();
            let near = if temps.is_empty() {
                "the same temperature".to_string()
            } else {
                format!("{:.0}°C", median(&temps))
            };
            d.help = Some(format!(
                "shoot ~{} darks at {} with the sensor near {}",
                lim.min_darks,
                describe(first),
                near
            ));
            out.push(d);
            continue;
        }

        if matching.len() < lim.min_darks {
            let mut d = warn(
                "W103",
                "few-darks",
                matching[0],
                "file",
                format!("only {} darks for {} ({} wanted)", matching.len(), describe(first), lim.min_darks),
            );
            d.label = "first of them".to_string();
            d.help = Some("a master dark from a handful of frames adds its own noise to every light".to_string());
            out.push(d);
        }

        // temperature
        let lt: Vec<f64> = group.iter().filter_map(|f| f.temp).collect();
        let dt: Vec<f64> = matching.iter().filter_map(|f| f.temp).collect();
        if !lt.is_empty() && !dt.is_empty() {
            let (lm, dm) = (median(&lt), median(&dt));
            if (lm - dm).abs() > lim.dark_temp_tol {
                let mut d = warn(
                    "W102",
                    "dark-temp",
                    first,
                    "temp",
                    format!("darks were taken at {:.1}°C but these lights at {:.1}°C", dm, lm),
                );
                d.label = format!("median light temp {:.1}°C", lm);
                d.notes.push(format!(
                    "dark current roughly doubles every 5-6°C, tolerance is {:.1}°C",
                    lim.dark_temp_tol
                ));
                d.help = Some(format!("reshoot the darks at {:.0}°C or set the cooler target to {:.0}°C", lm, dm));
                out.push(d);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lint::testutil::*;

    fn run(body: &str) -> Vec<Diagnostic> {
        let s = session(body);
        let mut out = Vec::new();
        check_darks(&s, &Limits::default(), &mut out);
        out
    }

    #[test]
    fn matching_darks_are_fine() {
        let body = rows("light", 10, "Ha", 300.0, 120, 40, -10.0, 1) + &rows("dark", 20, "", 300.0, 120, 40, -10.0, 1);
        assert!(run(&body).is_empty());
    }

    #[test]
    fn missing_darks() {
        let body = rows("light", 8, "SII", 600.0, 120, 40, -10.0, 1) + &rows("dark", 20, "", 300.0, 120, 40, -10.0, 1);
        let d = run(&body);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].code, "E101");
        assert!(d[0].notes[0].contains("only at 300s"), "{:?}", d[0].notes);
    }

    #[test]
    fn no_darks_at_all() {
        let d = run(&rows("light", 3, "Ha", 300.0, 120, 40, -10.0, 1));
        assert_eq!(d.len(), 1);
        assert!(d[0].notes[0].contains("no dark frames"));
    }

    #[test]
    fn different_gain_is_not_a_match() {
        let body = rows("light", 5, "Ha", 300.0, 120, 40, -10.0, 1) + &rows("dark", 20, "", 300.0, 100, 40, -10.0, 1);
        let d = run(&body);
        assert_eq!(d[0].code, "E101");
    }

    #[test]
    fn warm_darks() {
        let body = rows("light", 10, "Ha", 300.0, 120, 40, -5.0, 1) + &rows("dark", 20, "", 300.0, 120, 40, -10.0, 1);
        let d = run(&body);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].code, "W102");
    }

    #[test]
    fn darks_without_temp_are_not_flagged() {
        let body = rows("light", 10, "Ha", 300.0, 120, 40, -10.0, 1) + &rows("dark", 20, "", 300.0, 120, 40, -10.0, 1);
        // blank out the temp column of the darks
        let body = body.replace(",dark,,300,120,40,-10,1,", ",dark,,300,120,40,,1,");
        assert!(run(&body).is_empty());
    }

    #[test]
    fn help_uses_median_temp() {
        let body = rows("light", 3, "Ha", 300.0, 120, 40, -4.0, 1) + &rows("light", 3, "Ha", 300.0, 120, 40, -8.0, 1);
        let d = run(&body);
        let h = d[0].help.as_ref().unwrap();
        assert!(h.contains("-6°C"), "{}", h);
    }

    #[test]
    fn too_few_darks() {
        let body = rows("light", 10, "Ha", 300.0, 120, 40, -10.0, 1) + &rows("dark", 5, "", 300.0, 120, 40, -10.0, 1);
        let d = run(&body);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].code, "W103");
    }
}
