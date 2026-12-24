use crate::lint::Limits;

#[derive(Debug, Clone, Default)]
pub struct Config {
    pub limits: Limits,
    /// rule codes or names to silence
    pub allow: Vec<String>,
    pub deny_warnings: bool,
}

/// every rule we can emit: (code, name, one line description)
pub const RULES: &[(&str, &str, &str)] = &[
    (
        "E001",
        "parse-error",
        "a row or the header of the csv can't be read",
    ),
    (
        "E101",
        "missing-darks",
        "lights have no dark frames with the same exposure/gain/offset/bin",
    ),
    (
        "W102",
        "dark-temp",
        "dark frames were taken at a different sensor temperature",
    ),
    (
        "W103",
        "few-darks",
        "not enough dark frames for a clean master",
    ),
    (
        "E201",
        "missing-flats",
        "a filter used by the lights has no flats",
    ),
    (
        "W202",
        "flat-rotation",
        "flats were shot at a different rotator angle",
    ),
    (
        "W203",
        "flat-level",
        "flat median ADU is too dim or too bright",
    ),
    ("W204", "few-flats", "not enough flats for a filter"),
    (
        "W205",
        "no-flat-calibration",
        "no bias / dark flats to calibrate the flats",
    ),
    ("W206", "few-bias", "not enough bias frames"),
    (
        "W301",
        "outlier-sub",
        "light with much worse HFR or far fewer stars than the rest",
    ),
    (
        "W302",
        "temp-drift",
        "sensor temperature drifts during a night",
    ),
    (
        "W303",
        "time-gap",
        "unexpected long gap between lights inside a night",
    ),
    ("W304", "duplicate-file", "the same file is listed twice"),
    (
        "E305",
        "mixed-gain",
        "lights of one filter use different gain/offset",
    ),
    ("W307", "few-lights", "very few lights for a filter"),
];

pub fn is_known_rule(s: &str) -> bool {
    RULES
        .iter()
        .any(|(c, n, _)| c.eq_ignore_ascii_case(s) || n.eq_ignore_ascii_case(s))
}

impl Config {
    pub fn is_allowed(&self, code: &str, name: &str) -> bool {
        self.allow
            .iter()
            .any(|a| a.eq_ignore_ascii_case(code) || a.eq_ignore_ascii_case(name))
    }

    /// tiny toml subset: [limits] / [rules] sections, `key = value`, one-line string arrays
    pub fn parse(text: &str, path: &str) -> Result<Config, String> {
        let mut cfg = Config::default();
        let mut section = String::new();

        for (i, raw) in text.lines().enumerate() {
            let line = strip_comment(raw).trim();
            if line.is_empty() {
                continue;
            }
            let here = |msg: String| format!("{}:{}: {}", path, i + 1, msg);

            if let Some(rest) = line.strip_prefix('[') {
                let name = rest
                    .strip_suffix(']')
                    .ok_or_else(|| here("unterminated section header".into()))?;
                section = name.trim().to_string();
                if section != "limits" && section != "rules" {
                    return Err(here(format!("unknown section [{}]", section)));
                }
                continue;
            }

            let (k, v) = line
                .split_once('=')
                .ok_or_else(|| here(format!("expected `key = value`, got `{}`", line)))?;
            let (k, v) = (k.trim(), v.trim());

            match section.as_str() {
                "limits" => cfg.limits.set(k, v).map_err(here)?,
                "rules" => match k {
                    "allow" => {
                        cfg.allow = parse_str_array(v).map_err(here)?;
                        for a in &cfg.allow {
                            if !is_known_rule(a) {
                                return Err(here(format!("unknown rule `{}` in allow list", a)));
                            }
                            if a.eq_ignore_ascii_case("E001")
                                || a.eq_ignore_ascii_case("parse-error")
                            {
                                return Err(here(
                                    "parse errors can't be allowed, fix the csv".to_string(),
                                ));
                            }
                        }
                    }
                    "deny_warnings" => {
                        cfg.deny_warnings = match v {
                            "true" => true,
                            "false" => false,
                            _ => {
                                return Err(here(format!(
                                    "deny_warnings must be true or false, not `{}`",
                                    v
                                )));
                            }
                        }
                    }
                    _ => return Err(here(format!("unknown key `{}` in [rules]", k))),
                },
                _ => return Err(here("key outside of a section".into())),
            }
        }
        cfg.limits
            .validate()
            .map_err(|e| format!("{}: {}", path, e))?;
        Ok(cfg)
    }
}

fn strip_comment(s: &str) -> &str {
    // good enough, we have no strings with # in them. this would cut a quoted '#' too
    // (FIXME if a rule name or something ever contains one)
    match s.find('#') {
        Some(i) => &s[..i],
        None => s,
    }
}

fn parse_str_array(v: &str) -> Result<Vec<String>, String> {
    let inner = v
        .strip_prefix('[')
        .and_then(|x| x.strip_suffix(']'))
        .ok_or_else(|| format!("expected an array like [\"a\", \"b\"], got `{}`", v))?;
    let mut out = Vec::new();
    for part in inner.split(',') {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        let s = p
            .strip_prefix('"')
            .and_then(|x| x.strip_suffix('"'))
            .ok_or_else(|| format!("array items must be quoted, got `{}`", p))?;
        out.push(s.to_string());
    }
    Ok(out)
}

impl Limits {
    pub fn validate(&self) -> Result<(), String> {
        if !(self.adu_full_scale > 0.0) {
            return Err("adu_full_scale must be positive".to_string());
        }
        if !(0.0..=1.0).contains(&self.flat_adu_min) || !(0.0..=1.0).contains(&self.flat_adu_max) {
            return Err("flat_adu_min and flat_adu_max are fractions between 0 and 1".to_string());
        }
        if self.flat_adu_min >= self.flat_adu_max {
            return Err(format!(
                "flat_adu_min ({}) has to be lower than flat_adu_max ({})",
                self.flat_adu_min, self.flat_adu_max
            ));
        }
        let nonneg = [
            ("dark_temp_tol", self.dark_temp_tol),
            ("flat_rot_tol", self.flat_rot_tol),
            ("temp_spread", self.temp_spread),
            ("gap_min_secs", self.gap_min_secs),
            ("new_night_gap", self.new_night_gap),
        ];
        for (name, v) in nonneg {
            if v < 0.0 || v.is_nan() {
                return Err(format!("{} can't be negative", name));
            }
        }
        if !(self.hfr_factor > 1.0) {
            return Err("hfr_factor has to be bigger than 1".to_string());
        }
        if !(self.stars_ratio > 0.0 && self.stars_ratio < 1.0) {
            return Err("stars_ratio has to be between 0 and 1".to_string());
        }
        Ok(())
    }

    pub fn set(&mut self, key: &str, val: &str) -> Result<(), String> {
        let f = || {
            val.parse::<f64>()
                .map_err(|_| format!("`{}` is not a number (for {})", val, key))
        };
        let n = || {
            val.parse::<usize>()
                .map_err(|_| format!("`{}` is not a whole number (for {})", val, key))
        };
        match key {
            "dark_temp_tol" => self.dark_temp_tol = f()?,
            "min_darks" => self.min_darks = n()?,
            "min_flats" => self.min_flats = n()?,
            "min_bias" => self.min_bias = n()?,
            "min_lights" => self.min_lights = n()?,
            "flat_rot_tol" => self.flat_rot_tol = f()?,
            "flat_adu_min" => self.flat_adu_min = f()?,
            "flat_adu_max" => self.flat_adu_max = f()?,
            "adu_full_scale" => self.adu_full_scale = f()?,
            "hfr_factor" => self.hfr_factor = f()?,
            "stars_ratio" => self.stars_ratio = f()?,
            "temp_spread" => self.temp_spread = f()?,
            "gap_factor" => self.gap_factor = f()?,
            "gap_min_secs" => self.gap_min_secs = f()?,
            "new_night_gap" => self.new_night_gap = f()?,
            _ => return Err(format!("unknown limit `{}`", key)),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_example() {
        let txt = "# my rig\n[limits]\nmin_darks = 25\ndark_temp_tol = 1.5 # tight\n\n[rules]\nallow = [\"few-bias\", \"W203\"]\ndeny_warnings = true\n";
        let c = Config::parse(txt, "x.toml").unwrap();
        assert_eq!(c.limits.min_darks, 25);
        assert_eq!(c.limits.dark_temp_tol, 1.5);
        assert!(c.deny_warnings);
        assert!(c.is_allowed("W206", "few-bias"));
        assert!(c.is_allowed("W203", "flat-level"));
        assert!(!c.is_allowed("W204", "few-flats"));
    }

    #[test]
    fn errors_have_line_numbers() {
        let e = Config::parse("[limits]\nmin_darks = lots\n", "x.toml").unwrap_err();
        assert!(e.starts_with("x.toml:2:"), "{}", e);
        let e = Config::parse("[limits]\nbogus = 1\n", "x.toml").unwrap_err();
        assert!(e.contains("unknown limit"));
        let e = Config::parse("[rules]\nallow = [\"nope\"]\n", "x.toml").unwrap_err();
        assert!(e.contains("unknown rule"));
        let e = Config::parse("[extra]\n", "x.toml").unwrap_err();
        assert!(e.contains("unknown section"));
    }

    #[test]
    fn validation() {
        let e = Config::parse("[limits]\nflat_adu_min = 0.9\n", "x.toml").unwrap_err();
        assert!(e.contains("lower than flat_adu_max"), "{}", e);
        let e = Config::parse("[limits]\nadu_full_scale = 0\n", "x.toml").unwrap_err();
        assert!(e.contains("positive"));
        let e = Config::parse("[limits]\ndark_temp_tol = -1\n", "x.toml").unwrap_err();
        assert!(e.contains("negative"));
        let e = Config::parse("[rules]\nallow = [\"E001\"]\n", "x.toml").unwrap_err();
        assert!(e.contains("can't be allowed"));
        // 14-bit scaled camera is fine
        assert!(Config::parse("[limits]\nadu_full_scale = 16383\n", "x.toml").is_ok());
    }

    #[test]
    fn rule_table_is_consistent() {
        // codes must be unique
        for (i, a) in RULES.iter().enumerate() {
            for b in &RULES[i + 1..] {
                assert_ne!(a.0, b.0);
                assert_ne!(a.1, b.1);
            }
        }
    }
}
