# subframe-lint

A linter for astrophotography stacking sessions. You give it a CSV list of your frames
(lights, darks, flats, bias) and it tells you what is missing or doesn't match *before* you
spend an evening in PixInsight / Siril / DSS and find out the hard way:

- lights with no darks at the same exposure / gain / offset / binning
- darks taken at a different sensor temperature
- filters that have no flats, flats at a different rotator angle, flats that are too dim or too bright
- nothing to calibrate the flats with (no bias, no dark flats)
- outlier subs (bad HFR, far fewer stars), temperature drift, gaps inside a night, duplicate files,
  mixed gain within one filter

Diagnostics look like rustc's, pointing at the exact field in the CSV.
No dependencies, std only.

## Build

```
cargo build --release
cargo test
```

The binary ends up in `target/release/subframe-lint`.

## Run

```
subframe-lint [options] <frames.csv>

  --config <file>       thresholds / allow list (toml), default: subframe-lint.toml next to the csv or in cwd
  --allow <rule>        silence a rule by code (W203) or name (flat-level), repeatable
  --deny-warnings       exit 1 on warnings too
  --format <text|json>  default text
  --no-color
  --list-rules
```

Exit code is 0 when there are no errors, 1 when there are errors (or warnings with
`--deny-warnings`), 2 for bad usage or unreadable files.

### Example

```
$ subframe-lint examples/pelican-narrowband.csv

error[E101]: no darks match 8 light frames at 600s, gain 120, offset 40, bin 1
  --> examples/pelican-narrowband.csv:30:48
   |
30 | lights/SII/IC5070_SII_600s_0001.fits,light,SII,600,120,40,-4.3,1,2026-10-08T19:50:00,IC5070,2.77,1233,85.5,
   |                                                ^^^ 8 lights like this
   |
   = note: darks with gain 120 offset 40 exist, but only at 300s
   = help: shoot ~15 darks at 600s, gain 120, offset 40, bin 1 with the sensor near -3°C

warning[W203]: flats for OIII have a median level of 51861 ADU (79% of full scale)
...
error: subframe-lint found 3 errors and 7 warnings
```

`examples/clean-m42.csv` is a session that passes, `examples/pelican-narrowband.csv` has a
bunch of planted problems, `examples/windows-export.csv` has backslash paths.
`examples/gen_samples.py` regenerates the first two.

## Input format

CSV with a header row, columns in any order, `#` lines are comments. Required: `file`, `type`,
`exp`, `gain`. Optional: `filter`, `offset`, `temp`, `bin`, `time`, `target`, `hfr`, `stars`,
`rot`, `adu`.

| column | meaning |
| --- | --- |
| type | `light`, `dark`, `flat`, `bias` (or `offset`), `darkflat` |
| exp | seconds |
| temp | sensor temperature, °C |
| time | exposure **start**, `2026-10-03T20:05:00` (space instead of T is fine) |
| hfr, stars | per-sub star measurements from your capture/analysis software |
| rot | rotator angle, degrees |
| adu | mean/median ADU of the frame (flats), 16-bit scale by default |

Missing optional columns just switch the rules that need them off.

## Config

```toml
[limits]
min_darks = 20
dark_temp_tol = 1.5

[rules]
allow = ["few-lights"]
deny_warnings = false
```

See `examples/rig.toml` for all the knobs, `--list-rules` for the rule names.

## Known limitations

- Input is a CSV, not the FITS/XISF files themselves (#8). Export one from your capture software
  or a script that dumps headers.
- Quoted CSV fields work but the carets can be a bit off (#21).
- Duplicate detection compares file names as plain strings, so `a\b.fits` and `a/b.fits` are different.
- Flat rotator angle is compared against the median of all lights of that filter, not per mosaic panel.
- The thresholds are rules of thumb for cooled CMOS cameras, not science. Tune them.
- Times have no time zone, they are only compared with each other.

## License

MIT
