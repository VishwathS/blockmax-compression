#!/usr/bin/env python3
"""Plots for a codec_lab run (stdlib + gnuplot's pngcairo; run with `python3 -I`).

Usage:
    python3 -I scripts/plot_codec_lab.py ~/lsp-work/results/<name>        # reads <name>.csv
        [--codecs Raw,SimdBp256,...]   (default: every codec that is not a _T sweep point, max 8)
        [--level blocks|superblocks]   (default blocks)

Writes next to the CSV (refuses to overwrite):
    <name>_size_by_bin.png      bits per nonzero vs list-length bin, one line per codec (log y)
    <name>_window_by_bin.png    ns per window decode vs list-length bin (blocks level only)
    <name>_sweep.png            sparse-threshold sweep: total bytes vs query-weighted ns/window,
                                if the CSV has ParkerHybridRepro_T* rows
Colors: the dataviz skill's validated categorical palette, in fixed slot order; every series also
has its own point shape, and a legend, so identity never depends on color alone.
"""
import argparse
import csv
import os
import subprocess
import sys

# Validated categorical slots (light mode), fixed order.
PALETTE = ["#2a78d6", "#eb6834", "#1baf7a", "#eda100", "#e87ba4", "#008300", "#6250d6", "#e34948"]
POINTS = [7, 5, 9, 11, 13, 15, 4, 6]  # filled circle, square, triangle, ... (gnuplot pt)
TEXT = "#3d3d3a"
GRID = "#e4e3dd"


def load(path):
    with open(path, encoding="utf-8") as f:
        return list(csv.DictReader(f))


def common_header(out, title, xlabel, ylabel, logy=False, logx=False):
    lines = [
        f"set terminal pngcairo size 1100,650 font 'Lato,11' background '#ffffff'",
        f"set output '{out}'",
        f"set title '{title}' textcolor rgb '{TEXT}'",
        f"set xlabel '{xlabel}' textcolor rgb '{TEXT}'",
        f"set ylabel '{ylabel}' textcolor rgb '{TEXT}'",
        f"set border 3 lc rgb '{TEXT}' lw 1",
        "set tics nomirror textcolor rgb '#5f5e5a'",
        f"set grid ytics lc rgb '{GRID}' lw 1 dt 1",
        "set key outside right top vertical textcolor rgb '#3d3d3a' spacing 1.3",
    ]
    if logy:
        lines.append("set logscale y")
    if logx:
        lines.append("set logscale x")
    return lines


def by_bin_plot(rows, codecs, level, column, out, title, ylabel, logy):
    lines = common_header(out, title, "list length bin (nonzero block maxes per term, lower edge)", ylabel, logy=logy)
    bins = sorted({int(r["bin"]) for r in rows if r["bin"] != "ALL" and r["level"] == level})
    lines.append("set xtics (" + ", ".join(f"'{2 ** (b - 1) if b else 0}' {b}" for b in bins) + ") rotate by -45")
    plots, data = [], []
    for i, c in enumerate(codecs):
        pts = [(int(r["bin"]), r[column]) for r in rows
               if r["codec"] == c and r["level"] == level and r["bin"] != "ALL" and r[column] != ""]
        if not pts:
            continue
        data.append(f"$D{i} << EOD")
        data.extend(f"{b} {v}" for b, v in sorted(pts))
        data.append("EOD")
        plots.append(f"$D{i} using 1:2 with linespoints lw 2 lc rgb '{PALETTE[i]}' pt {POINTS[i]} ps 1.1 title '{c}'")
    if not plots:
        return False
    script = "\n".join(data + lines + ["plot " + ", \\\n  ".join(plots)]) + "\n"
    subprocess.run(["gnuplot"], input=script, text=True, check=True)
    return True


def sweep_plot(rows, out):
    pts = []
    for r in rows:
        if r["bin"] != "ALL" or r["level"] != "blocks":
            continue
        name = r["codec"]
        if name.startswith("ParkerHybridRepro_T") or name == "ParkerHybridRepro":
            t = name.split("_T")[1] if "_T" in name else "inf"
            sb = next(x for x in rows if x["codec"] == name and x["bin"] == "ALL" and x["level"] == "superblocks")
            total_gb = (int(r["bytes"]) + int(sb["bytes"])) / 1e9
            if r["ns_window"]:
                pts.append((total_gb, float(r["ns_window"]), t))
    if len(pts) < 2:
        return False
    pts.sort()
    lines = common_header(out, "Sparse-threshold sweep (ParkerHybridRepro, sparse only if pairs <= T)",
                          "blocks + superblocks size (GB)", "ns per window (query-weighted, blocks)")
    lines.append("set key off")
    data = ["$S << EOD"] + [f"{x} {y} T={t}" for x, y, t in pts] + ["EOD"]
    plot = (f"plot $S using 1:2 with linespoints lw 2 lc rgb '{PALETTE[0]}' pt 7 ps 1.2, "
            f"$S using 1:2:3 with labels offset char 1.2,0.8 textcolor rgb '{TEXT}'")
    subprocess.run(["gnuplot"], input="\n".join(data + lines + [plot]) + "\n", text=True, check=True)
    return True


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("prefix")
    ap.add_argument("--codecs")
    ap.add_argument("--level", default="blocks", choices=["blocks", "superblocks"])
    a = ap.parse_args(argv)
    rows = load(a.prefix + ".csv")
    if a.codecs:
        codecs = a.codecs.split(",")
    else:
        seen = []
        for r in rows:
            if "_T" not in r["codec"] and r["codec"] not in seen:
                seen.append(r["codec"])
        codecs = seen
    if len(codecs) > len(PALETTE):
        sys.exit(f"at most {len(PALETTE)} codecs per chart (got {len(codecs)}); pass --codecs")
    sfx = "" if a.level == "blocks" else "_superblocks"
    outs = {k: f"{a.prefix}_{k}{sfx}.png" for k in ("size_by_bin", "window_by_bin", "sweep")}
    for p in outs.values():
        if os.path.exists(p):
            sys.exit(f"{p} exists; not overwriting")
    made = []
    if by_bin_plot(rows, codecs, a.level, "bits_per_nonzero", outs["size_by_bin"],
                   f"Size per nonzero block max ({a.level})", "bits per nonzero (log)", True):
        made.append(outs["size_by_bin"])
    if a.level == "blocks" and by_bin_plot(rows, codecs, a.level, "ns_window", outs["window_by_bin"],
                                           "Decode one 16-value window (random windows, query-weighted terms)",
                                           "ns per window", False):
        made.append(outs["window_by_bin"])
    if a.level == "blocks" and sweep_plot(rows, outs["sweep"]):
        made.append(outs["sweep"])
    for p in made:
        print("wrote", p)
    return 0


if __name__ == "__main__":
    sys.exit(main())
