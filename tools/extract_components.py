"""Extract published component references into a new directory (Python 3.10+, Pillow).

Offline: python tools/extract_components.py --source-dir SOURCES --out NEWDIR
Online:  python tools/extract_components.py --download --out NEWDIR
"""
import argparse
import colorsys
import csv
import hashlib
from pathlib import Path
from statistics import median
from urllib.request import Request, urlopen
import xml.etree.ElementTree as ET

LICENSE = "https://creativecommons.org/licenses/by/4.0/"
ASSET_BASE = "https://mdpi-res.com"
SOURCES = {
    "damper.xml": (
        "https://www.ebi.ac.uk/europepmc/webservices/rest/PMC10164761/fullTextXML",
        "91bbd74d687a6aca4a496abfefd57b75cb9ec76f918470bdfdfbcce3fe0bd876",
    ),
    "nam-fig13.png": (
        ASSET_BASE + "/sensors/sensors-15-28385/article_deploy/html/images/sensors-15-28385-g013-1024.png",
        "67b1456684880e0fc771004e7661474257529465a456a15a6b6b126789a91f21",
    ),
    "nam-fig14.png": (
        ASSET_BASE + "/sensors/sensors-15-28385/article_deploy/html/images/sensors-15-28385-g014-1024.png",
        "38aec2fe9ec4e85f51f753bfaae5ef29a9386b3fcb689f76cf79c256f0a4bf73",
    ),
    "sensors-005.jpg": (
        ASSET_BASE + "/sensors/sensors-22-06380/article_deploy/html/images/sensors-22-06380-g005-550.jpg",
        "895389029ff4a9e26fb73fd76ab5ad3e4e13583e034313dc89d99b428f0f9053",
    ),
    "sensors-010.jpg": (
        ASSET_BASE + "/sensors/sensors-22-06380/article_deploy/html/images/sensors-22-06380-g010-550.jpg",
        "c7bf660afda9ce512c0f59daaddc865b53a2c56b1e1d8e98944fa57504599271",
    ),
}
MAX_DOWNLOAD = 8 * 1024 * 1024


def collect(out, source_dir):
    for name, (url, expected) in SOURCES.items():
        if source_dir is None:
            request = Request(url, headers={"User-Agent": "VMS-public-component-extractor/1"})
            with urlopen(request, timeout=35) as response:
                data = response.read(MAX_DOWNLOAD + 1)
        else:
            data = (source_dir / name).read_bytes()
        # Keep the exact bytes fetched, including a mismatched response, for diagnosis.
        (out / name).write_bytes(data)
        if len(data) > MAX_DOWNLOAD or hashlib.sha256(data).hexdigest() != expected:
            raise ValueError(f"{name} differs from the pinned original; see the retained file in {out}")


def damper_rows(source):
    root = ET.parse(source).getroot()
    table = root.find(".//table-wrap[@id='tbl0002']")
    records = table.findall(".//tbody/tr")
    if len(records) != 7:
        raise ValueError("Unexpected damper table row count")
    for record in records:
        fields = ["".join(cell.itertext()).strip() for cell in record.findall("./td")]
        if len(fields) != 10:
            raise ValueError("Unexpected damper table width")
        cycle = int(fields[0])
        for repeat in range(1, 4):
            offset = 1 + 3 * (repeat - 1)
            speed, rebound, compression = fields[offset:offset + 3]
            yield (repeat, cycle, float(speed), int(rebound), int(compression),
                   "validation" if repeat == 3 else "calibration")


def nam_rows(out, image):
    # Image columns and rows at the axis endpoints. The legend ends above ymin.
    for figure, surface, mu, x0, x1, y0, y1, ymin in (
        (13, "dry", 0.9, 142, 983, 565, 17, 85),
        (14, "low_mu", 0.3, 142, 985, 566, 18, 92),
    ):
        with image.open(out / f"nam-fig{figure}.png") as original:
            pixels = original.convert("RGB").load()
        for x in range(x0, x1 + 1):
            rows = []
            for y in range(ymin, y0 + 1):
                r, g, b = pixels[x, y]
                if b - r >= 50 and b - g >= 30 and r < 100:
                    rows.append(y)
            if rows:
                scale = 2000 / (y0 - y1)
                forces = [round((y0 - y) * scale, 1) for y in (rows[-1], median(rows), rows[0])]
                yield (figure, surface, mu, round(0.14 * (x - x0) / (x1 - x0), 6),
                       *forces, len(rows))


def marker_rows(source, image, xs, limits, hue_ranges):
    # Search a narrow band about each speed tick. Full-column hue bins distinguish
    # the five load series by the colours in the source legend.
    with image.open(source) as original:
        pixels = original.convert("RGB").load()
    ymin, ymax = limits
    result = []
    for x in xs:
        rows_by_colour = [[] for _ in hue_ranges]
        for dx in range(-3, 4):
            for y in range(ymin, ymax + 1):
                colour = pixels[round(x) + dx, y]
                if max(colour) - min(colour) < 45:
                    continue
                hue = colorsys.rgb_to_hsv(*colour)[0]
                for index, (lower, upper) in enumerate(hue_ranges):
                    if lower <= hue <= upper or lower < 0 and hue >= lower + 1:
                        rows_by_colour[index].append(y)
                        break
        result.append([median(rows) if rows else None for rows in rows_by_colour])
    return result


def lateral_rows(out, image):
    relaxation_x = (54, 150, 246, 342, 438)
    stiffness_x = (46, 143, 240, 337.5, 434.5)
    hues = ((0.47, 0.68), (-0.06, 0.07), (0.075, 0.17), (0.72, 0.93), (0.19, 0.42))
    relax = marker_rows(out / "sensors-005.jpg", image, relaxation_x, (10, 217), hues)
    stiff = marker_rows(out / "sensors-010.jpg", image, stiffness_x, (25, 220), hues)
    # Missing fields match the conservative overlap exclusions from the visual
    # review. Any other undetected marker fails rather than inventing a value.
    for row, load in enumerate((2000, 3000, 4000, 5000, 6000)):
        for col, speed in enumerate((30, 40, 50, 60, 70)):
            ry, sy = relax[col][row], stiff[col][row]
            blank_relax = row in (3, 4) and col == 3
            blank_stiff = row in (3, 4) and col <= 2
            if (ry is None and not blank_relax) or (sy is None and not blank_stiff):
                raise ValueError(f"Unreadable series at {load} N and {speed} km/h")
            length = "" if blank_relax else round(1 - (ry - 9.5) * 0.6 / (200.5 - 9.5), 3)
            stiffness = "" if blank_stiff else round(60000 - (sy - 25.5) * 30000 / (208.5 - 25.5))
            yield (load, speed, 230, 60, 2, 1, length, stiffness,
                   relaxation_x[col], ry, stiffness_x[col], sy, blank_relax, blank_stiff)


def write_csv(path, fields, rows, expected):
    with path.open("x", encoding="utf-8", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(fields.split())
        count = 0
        for row in rows:
            writer.writerow(row)
            count += 1
    if count != expected:
        raise ValueError(f"{path.name}: expected {expected} rows, got {count}")


def provenance(out):
    notes = f"""# Public component references

License for the original works and the resulting adaptations: CC BY 4.0 ({LICENSE}).
The SHA-256 values below identify the source bytes used.

- Nurchasanah, Suhendro and Satyarno (2023), https://doi.org/10.1016/j.dib.2023.109166,
  section 2.1 Table 2. Front Mitsubishi Kuda RE 20 damper, ±25 mm stroke.
  Speed and forces are positive magnitudes. Repeats 1–2 calibrate, repeat 3
  checks the same component. No direct history or variation between specimens.
- Kanghyun Nam (2015), https://doi.org/10.3390/s151128385, Figs. 13–14.
  RGB extraction of blue experimental trace at each x pixel, excluding the
  red fit and legend. Blue pixel range is a plot extent, not an uncertainty
  interval. Units and signs follow the published positive quadrant. The source
  does not provide per-wheel loads, time order, or longitudinal forces here.
- Alcázar Vargas et al. (2022), https://doi.org/10.3390/s22176380, Figs. 5 and 10.
  Single passenger tire, 230 kPa, 60 °C, ±2° at 1 Hz. The plotted values are
  first-order parameters identified per test from measured force. The JPEG
  digitization uses coordinate calibration and hue masks at the speed ticks.
  It excludes marker overlaps and does not include the across-condition fits.
  Output pixel coordinates refer to publisher JPEGs. The underlying fits and
  raw force time series cannot be reproduced from these plot images.

## Pinned originals

"""
    sources = "\n".join(f"- {name}: {url} (SHA-256 {digest})"
                        for name, (url, digest) in SOURCES.items())
    (out / "PROVENANCE.md").write_text(notes + sources + "\n", encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True, help="new output directory")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--source-dir", type=Path, help="existing directory containing the five originals")
    mode.add_argument("--download", action="store_true", help="fetch only the pinned publisher originals")
    args = parser.parse_args()
    try:
        from PIL import Image

        args.out.mkdir()
        provenance(args.out)
        collect(args.out, args.source_dir)
        write_csv(args.out / "kuda-damper.csv",
                  "test_repeat source_cycle speed_mps rebound_force_magnitude_N compression_force_magnitude_N role",
                  damper_rows(args.out / "damper.xml"), 21)
        write_csv(args.out / "nam-front-tire-digitized.csv",
                  "source_figure surface approximate_mu plotted_front_slip_rad plotted_lateral_force_low_N "
                  "plotted_lateral_force_median_N plotted_lateral_force_high_N blue_pixel_count",
                  nam_rows(args.out, Image), 1617)
        write_csv(args.out / "austone-lateral-dynamics.csv",
                  "normal_load_N speed_kmh inflation_pressure_kPa tire_temperature_C slip_amplitude_deg frequency_Hz "
                  "relaxation_length_m cornering_stiffness_N_per_rad fig5_x_px fig5_y_px fig10_x_px fig10_y_px "
                  "fig5_marker_overlap fig10_marker_overlap", lateral_rows(args.out, Image), 25)
    except (ImportError, OSError, ValueError, ET.ParseError) as exc:
        parser.exit(1, f"{exc}\n")
    print(args.out)


if __name__ == "__main__":
    main()
