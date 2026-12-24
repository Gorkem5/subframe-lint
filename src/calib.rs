use crate::diag::Diagnostic;
use crate::frame::{Frame, FrameType};
use crate::lint::{Limits, error, frames_of, median, warn};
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
    format!(
        "{}, gain {}, offset {}, bin {}",
        fmt_exp(f.exp),
        f.gain,
        f.offset,
        f.bin
    )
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
                format!(
                    "no darks match {} light frames at {}",
                    group.len(),
                    describe(first)
                ),
            );
            d.label = format!("{} lights like this", group.len());

            // see if there are near misses so the message can say something useful
            let same_exp_darks: Vec<&&Frame> = darks
                .iter()
                .filter(|x| same_exp(x.exp, first.exp))
                .collect();
            let same_gain_darks: Vec<&&Frame> = darks
                .iter()
                .filter(|x| x.gain == first.gain && x.offset == first.offset && x.bin == first.bin)
                .collect();
            if darks.is_empty() {
                d.notes
                    .push("there are no dark frames in the list at all".to_string());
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
                    describe(x)
                        .replace(&fmt_exp(x.exp), "")
                        .trim_start_matches(", "),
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
                format!(
                    "only {} darks for {} ({} wanted)",
                    matching.len(),
                    describe(first),
                    lim.min_darks
                ),
            );
            d.label = "first of them".to_string();
            d.help = Some(
                "a master dark from a handful of frames adds its own noise to every light"
                    .to_string(),
            );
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
                    format!(
                        "darks were taken at {:.1}°C but these lights at {:.1}°C",
                        dm, lm
                    ),
                );
                d.label = format!("median light temp {:.1}°C", lm);
                d.notes.push(format!(
                    "dark current roughly doubles every 5-6°C, tolerance is {:.1}°C",
                    lim.dark_temp_tol
                ));
                d.help = Some(format!(
                    "reshoot the darks at {:.0}°C or set the cooler target to {:.0}°C",
                    lm, dm
                ));
                out.push(d);
            }
        }
    }
}

fn same_filter(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

fn angle_diff(a: f64, b: f64) -> f64 {
    let d = (a - b).abs() % 360.0;
    if d > 180.0 { 360.0 - d } else { d }
}

fn filter_label(f: &str) -> String {
    if f.is_empty() {
        "(no filter)".to_string()
    } else {
        f.to_string()
    }
}

pub fn check_flats(session: &Session, lim: &Limits, out: &mut Vec<Diagnostic>) {
    let lights = frames_of(session, FrameType::Light);
    let flats = frames_of(session, FrameType::Flat);

    // distinct filters used by lights (case-insensitive), first seen order
    let mut filters: Vec<&str> = Vec::new();
    for l in &lights {
        if !filters.iter().any(|f| same_filter(f, &l.filter)) {
            filters.push(&l.filter);
        }
    }

    for filt in filters {
        let ls: Vec<&&Frame> = lights
            .iter()
            .filter(|l| same_filter(&l.filter, filt))
            .collect();
        let fs: Vec<&&Frame> = flats
            .iter()
            .filter(|f| same_filter(&f.filter, filt))
            .collect();
        let first = ls[0];

        if fs.is_empty() {
            let mut d = error(
                "E201",
                "missing-flats",
                first,
                "filter",
                format!(
                    "no flats for filter {} ({} lights)",
                    filter_label(filt),
                    ls.len()
                ),
            );
            d.label = "lights use this filter".to_string();
            let mut have: Vec<String> = Vec::new();
            for f in &flats {
                let l = filter_label(&f.filter);
                if !have.iter().any(|h| h.eq_ignore_ascii_case(&l)) {
                    have.push(l);
                }
            }
            if flats.is_empty() {
                d.notes
                    .push("there are no flat frames in the list at all".to_string());
            } else {
                d.notes
                    .push(format!("flats exist for: {}", have.join(", ")));
            }
            d.help = Some(
                "flats are per filter, dust and vignetting look different through every filter"
                    .to_string(),
            );
            out.push(d);
            continue;
        }

        if fs.len() < lim.min_flats {
            let mut d = warn(
                "W204",
                "few-flats",
                fs[0],
                "file",
                format!(
                    "only {} flats for filter {} ({} wanted)",
                    fs.len(),
                    filter_label(filt),
                    lim.min_flats
                ),
            );
            d.label = "first of them".to_string();
            out.push(d);
        }

        // rotator angle, only if both sides have it
        let lr: Vec<f64> = ls.iter().filter_map(|f| f.rot).collect();
        let fr: Vec<f64> = fs.iter().filter_map(|f| f.rot).collect();
        if !lr.is_empty() && !fr.is_empty() {
            let (a, b) = (median(&lr), median(&fr));
            if angle_diff(a, b) > lim.flat_rot_tol {
                let mut d = warn(
                    "W202",
                    "flat-rotation",
                    fs[0],
                    "rot",
                    format!(
                        "flats for {} were shot at {:.1}° but the lights at {:.1}°",
                        filter_label(filt),
                        b,
                        a
                    ),
                );
                d.label = "flat rotator angle".to_string();
                d.notes.push("dust shadows rotate with the camera, a different angle means they won't divide out".to_string());
                d.help = Some(format!("shoot new flats with the rotator at {:.1}°", a));
                out.push(d);
            }
        }

        // brightness
        let adus: Vec<f64> = fs.iter().filter_map(|f| f.adu).collect();
        if !adus.is_empty() {
            let m = median(&adus);
            let frac = m / lim.adu_full_scale;
            if frac < lim.flat_adu_min || frac > lim.flat_adu_max {
                let mut d = warn(
                    "W203",
                    "flat-level",
                    fs[0],
                    "adu",
                    format!(
                        "flats for {} have a median level of {:.0} ADU ({:.0}% of full scale)",
                        filter_label(filt),
                        m,
                        frac * 100.0
                    ),
                );
                d.label = "median of these flats".to_string();
                if frac > lim.flat_adu_max {
                    d.notes.push(
                        "bright flats start to leave the linear range of the sensor".to_string(),
                    );
                    d.help = Some(
                        "shorten the flat exposure or dim the panel, aim for 30-50%".to_string(),
                    );
                } else {
                    d.notes
                        .push("dim flats are noisy and you need many more of them".to_string());
                    d.help = Some("lengthen the flat exposure, aim for 30-50%".to_string());
                }
                out.push(d);
            }
        }
    }
}

pub fn check_bias(session: &Session, lim: &Limits, out: &mut Vec<Diagnostic>) {
    let flats = frames_of(session, FrameType::Flat);
    let bias = frames_of(session, FrameType::Bias);
    let dflats = frames_of(session, FrameType::DarkFlat);

    // every flat setup (gain/offset/bin) wants bias or dark flats with the same settings
    let mut setups: Vec<(i32, i32, u8)> = Vec::new();
    for f in &flats {
        let k = (f.gain, f.offset, f.bin);
        if !setups.contains(&k) {
            setups.push(k);
        }
    }

    for (gain, offset, bin) in setups {
        let fs: Vec<&&Frame> = flats
            .iter()
            .filter(|f| (f.gain, f.offset, f.bin) == (gain, offset, bin))
            .collect();
        let first = fs[0];
        let bs: Vec<&&Frame> = bias
            .iter()
            .filter(|b| (b.gain, b.offset, b.bin) == (gain, offset, bin))
            .collect();
        // dark flats have to cover every flat exposure in this setup
        let has_df = fs.iter().all(|f| {
            dflats
                .iter()
                .any(|d| (d.gain, d.offset, d.bin) == (gain, offset, bin) && same_exp(d.exp, f.exp))
        });

        if bs.is_empty() && !has_df {
            let mut d = warn(
                "W205",
                "no-flat-calibration",
                first,
                "file",
                format!(
                    "nothing to calibrate the flats with at gain {} offset {}",
                    gain, offset
                ),
            );
            d.label = "first flat".to_string();
            d.notes
                .push("no bias, and no dark flats at the same exposure".to_string());
            d.help = Some(format!(
                "shoot ~{} bias frames (shortest exposure) or dark flats",
                lim.min_bias
            ));
            out.push(d);
        } else if !bs.is_empty() && !has_df && bs.len() < lim.min_bias {
            let mut d = warn(
                "W206",
                "few-bias",
                bs[0],
                "file",
                format!(
                    "only {} bias frames at gain {} offset {} ({} wanted)",
                    bs.len(),
                    gain,
                    offset,
                    lim.min_bias
                ),
            );
            d.label = "first bias".to_string();
            out.push(d);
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
        let body = rows("light", 10, "Ha", 300.0, 120, 40, -10.0, 1)
            + &rows("dark", 20, "", 300.0, 120, 40, -10.0, 1);
        assert!(run(&body).is_empty());
    }

    #[test]
    fn missing_darks() {
        let body = rows("light", 8, "SII", 600.0, 120, 40, -10.0, 1)
            + &rows("dark", 20, "", 300.0, 120, 40, -10.0, 1);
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
        let body = rows("light", 5, "Ha", 300.0, 120, 40, -10.0, 1)
            + &rows("dark", 20, "", 300.0, 100, 40, -10.0, 1);
        let d = run(&body);
        assert_eq!(d[0].code, "E101");
    }

    #[test]
    fn warm_darks() {
        let body = rows("light", 10, "Ha", 300.0, 120, 40, -5.0, 1)
            + &rows("dark", 20, "", 300.0, 120, 40, -10.0, 1);
        let d = run(&body);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].code, "W102");
    }

    #[test]
    fn darks_without_temp_are_not_flagged() {
        let body = rows("light", 10, "Ha", 300.0, 120, 40, -10.0, 1)
            + &rows("dark", 20, "", 300.0, 120, 40, -10.0, 1);
        // blank out the temp column of the darks
        let body = body.replace(",dark,,300,120,40,-10,1,", ",dark,,300,120,40,,1,");
        assert!(run(&body).is_empty());
    }

    #[test]
    fn help_uses_median_temp() {
        let body = rows("light", 3, "Ha", 300.0, 120, 40, -4.0, 1)
            + &rows("light", 3, "Ha", 300.0, 120, 40, -8.0, 1);
        let d = run(&body);
        let h = d[0].help.as_ref().unwrap();
        assert!(h.contains("-6°C"), "{}", h);
    }

    #[test]
    fn too_few_darks() {
        let body = rows("light", 10, "Ha", 300.0, 120, 40, -10.0, 1)
            + &rows("dark", 5, "", 300.0, 120, 40, -10.0, 1);
        let d = run(&body);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].code, "W103");
    }

    fn run_flats(body: &str) -> Vec<Diagnostic> {
        let s = session_full(body);
        let mut out = Vec::new();
        check_flats(&s, &Limits::default(), &mut out);
        out
    }

    #[test]
    fn flats_ok_case_insensitive() {
        let body =
            frows("light", 10, "Ha", 300.0, 82.0, 0) + &frows("flat", 20, "ha", 3.0, 82.0, 31000);
        assert!(run_flats(&body).is_empty());
    }

    #[test]
    fn missing_flats_for_one_filter() {
        let body = frows("light", 10, "Ha", 300.0, 82.0, 0)
            + &frows("light", 4, "SII", 300.0, 82.0, 0)
            + &frows("flat", 20, "Ha", 3.0, 82.0, 31000);
        let d = run_flats(&body);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].code, "E201");
        assert!(d[0].message.contains("SII"));
        assert!(d[0].notes[0].contains("Ha"));
    }

    #[test]
    fn flat_rotation() {
        let body =
            frows("light", 10, "Ha", 300.0, 85.5, 0) + &frows("flat", 20, "Ha", 3.0, 82.0, 31000);
        let d = run_flats(&body);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].code, "W202");
    }

    #[test]
    fn rotation_wraps_around() {
        assert!(angle_diff(359.0, 1.0) < 2.5);
        assert!(angle_diff(10.0, 350.0) < 20.1);
    }

    #[test]
    fn flat_levels() {
        let bright = frows("light", 5, "OIII", 300.0, 82.0, 0)
            + &frows("flat", 20, "OIII", 6.0, 82.0, 52000);
        assert_eq!(run_flats(&bright)[0].code, "W203");
        let dim =
            frows("light", 5, "OIII", 300.0, 82.0, 0) + &frows("flat", 20, "OIII", 6.0, 82.0, 6000);
        let d = run_flats(&dim);
        assert_eq!(d[0].code, "W203");
        assert!(d[0].help.as_ref().unwrap().contains("lengthen"));
    }

    #[test]
    fn few_flats() {
        let body =
            frows("light", 5, "Ha", 300.0, 82.0, 0) + &frows("flat", 6, "Ha", 3.0, 82.0, 31000);
        assert_eq!(run_flats(&body)[0].code, "W204");
    }

    fn run_bias(body: &str) -> Vec<Diagnostic> {
        let s = session(body);
        let mut out = Vec::new();
        check_bias(&s, &Limits::default(), &mut out);
        out
    }

    #[test]
    fn bias_checks() {
        let flats = rows("flat", 20, "Ha", 3.0, 120, 40, -10.0, 1);
        assert_eq!(run_bias(&flats)[0].code, "W205");
        let few = flats.clone() + &rows("bias", 10, "", 0.0, 120, 40, -10.0, 1);
        assert_eq!(run_bias(&few)[0].code, "W206");
        let ok = flats.clone() + &rows("bias", 30, "", 0.0, 120, 40, -10.0, 1);
        assert!(run_bias(&ok).is_empty());
        let df = flats + &rows("darkflat", 20, "", 3.0, 120, 40, -10.0, 1);
        assert!(run_bias(&df).is_empty());
    }

    #[test]
    fn every_flat_setup_is_checked() {
        let body = rows("flat", 20, "L", 1.0, 100, 30, -10.0, 1)
            + &rows("flat", 20, "Ha", 3.0, 120, 40, -10.0, 1)
            + &rows("bias", 30, "", 0.0, 100, 30, -10.0, 1);
        let d = run_bias(&body);
        assert_eq!(d.len(), 1);
        assert!(d[0].message.contains("gain 120"));
    }

    #[test]
    fn bias_with_other_gain_does_not_count() {
        let body = rows("flat", 20, "Ha", 3.0, 120, 40, -10.0, 1)
            + &rows("bias", 30, "", 0.0, 100, 40, -10.0, 1);
        assert_eq!(run_bias(&body)[0].code, "W205");
    }
}
