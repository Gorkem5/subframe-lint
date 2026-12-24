# Regenerates the two sample frame lists in this folder.
# usage: python3 gen_samples.py <outdir>
import random, datetime, sys

random.seed(2412)
HDR = "file,type,filter,exp,gain,offset,temp,bin,time,target,hfr,stars,rot,adu"


def fmt(t):
    return t.strftime("%Y-%m-%dT%H:%M:%S")


def row(file, typ, filt, exp, gain, off, temp, binn, t, target, hfr="", stars="", rot="", adu=""):
    return ",".join(str(x) for x in [file, typ, filt, exp, gain, off, temp, binn, fmt(t), target, hfr, stars, rot, adu])


def lights(rows, prefix, filt, exp, n, start, gain, off, temp0, target, rot, hfr0=2.4, stars0=1800, binn=1, drift=0.0, tag=None, bad=None, gap=None):
    t = start
    for i in range(1, n + 1):
        temp = round(temp0 + drift * i + random.uniform(-0.3, 0.3), 1)
        hfr = round(hfr0 + random.uniform(-0.25, 0.25), 2)
        stars = int(stars0 + random.uniform(-120, 120))
        if bad and i in bad:
            hfr = round(hfr0 * 2.1, 2)
            stars = int(stars0 * 0.35)
        if gap and i == gap[0]:
            t += datetime.timedelta(minutes=gap[1])
        name = "lights/%s/%s_%s_%ds_%04d.fits" % (tag or filt, prefix, filt, exp, i)
        rows.append(row(name, "light", filt, exp, gain, off, temp, binn, t, target, hfr, stars, rot))
        t += datetime.timedelta(seconds=exp + 9 + random.randint(0, 3))
    return t


def calib(rows, typ, folder, filt, exp, n, start, gain, off, temp, binn=1, rot="", adu=None):
    t = start
    for i in range(1, n + 1):
        name = "%s/%s_%s_%04d.fits" % (folder, typ, (filt or "x") + ("_%ds" % exp if exp else ""), i)
        a = ""
        if adu:
            a = int(adu + random.uniform(-600, 600))
        rows.append(row(name, typ, filt, exp, gain, off, round(temp + random.uniform(-0.2, 0.2), 1), binn, t, "", rot=rot, adu=a))
        t += datetime.timedelta(seconds=exp + 4)
    return t


def clean():
    rows = []
    d = datetime.datetime(2026, 12, 2, 19, 40, 0)
    lights(rows, "M42", "", 120, 40, d, 100, 30, -10.0, "M42", 12.0, hfr0=2.1, stars0=2400, tag="osc")
    calib(rows, "dark", "darks", "", 120, 30, datetime.datetime(2026, 12, 3, 8, 15, 0), 100, 30, -10.0)
    calib(rows, "flat", "flats", "", 2, 30, datetime.datetime(2026, 12, 3, 9, 30, 0), 100, 30, -10.0, rot=12.0, adu=29500)
    calib(rows, "bias", "bias", "", 0, 30, datetime.datetime(2026, 12, 3, 9, 45, 0), 100, 30, -10.0)
    return rows


def pelican():
    rows = []
    tg = "IC5070"
    lights(rows, tg, "Ha", 300, 14, datetime.datetime(2026, 10, 3, 20, 5, 0), 120, 40, -10.0, tg, 82.0, hfr0=2.4, stars0=1800)
    # copy-paste mistake: the same file is listed twice
    rows.append(rows[3])
    lights(rows, tg, "OIII", 300, 12, datetime.datetime(2026, 10, 4, 20, 20, 0), 120, 40, -9.8, tg, 82.0, hfr0=2.5, stars0=1650, bad={7}, gap=(9, 42))
    # binning 2 slipped in
    i = [k for k, r in enumerate(rows) if "OIII_300s_0004" in r][0]
    rows[i] = rows[i].replace(",1,2026", ",2,2026", 1)
    lights(rows, tg, "SII", 600, 8, datetime.datetime(2026, 10, 8, 19, 50, 0), 120, 40, -5.0, tg, 85.5, hfr0=2.7, stars0=1200, drift=0.45)
    calib(rows, "dark", "darks", "", 300, 20, datetime.datetime(2026, 10, 9, 10, 0, 0), 120, 40, -10.0)
    calib(rows, "flat", "flats", "ha", 3, 20, datetime.datetime(2026, 10, 9, 12, 0, 0), 120, 40, -10.0, rot=82.0, adu=31000)
    calib(rows, "flat", "flats", "OIII", 6, 20, datetime.datetime(2026, 10, 9, 12, 20, 0), 120, 40, -10.0, rot=82.0, adu=52000)
    calib(rows, "bias", "bias", "", 0, 10, datetime.datetime(2026, 10, 9, 13, 0, 0), 120, 40, -10.0)
    return rows


if __name__ == "__main__":
    out = sys.argv[1] if len(sys.argv) > 1 else "."
    for name, fn in (("clean-m42.csv", clean), ("pelican-narrowband.csv", pelican)):
        with open(out + "/" + name, "w") as f:
            f.write("# frame list, one row per fits file\n")
            f.write(HDR + "\n")
            for r in fn():
                f.write(r + "\n")
