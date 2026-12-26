"""Draw two signals of one run with Matplotlib, Excel or MATLAB.

    python -I -B -X utf8 plot_signals.py --input input.json --engine matplotlib --output figure.png
    python -I -B -X utf8 plot_signals.py --input input.json --engine excel --output figure.xlsx
    python -I -B -X utf8 plot_signals.py --input input.json --engine matlab --output vms_plot.m

The desktop app embeds this file, plot_excel.py and plot_matlab.py and runs them
from a private folder. An existing output is never replaced.

Exit codes: 0 done, 2 wrong arguments or input, 3 a package or module is missing,
4 the output exists, 5 the figure could not be made. The reason is on stderr.
"""
import argparse
import io
import json
import math
import os
import sys
import unicodedata
from pathlib import Path

SUFFIX = {"matplotlib": ".png", "excel": ".xlsx", "matlab": ".m"}
BAD_INPUT, NO_MODULE, EXISTS, FAILED = 2, 3, 4, 5

SIZE_IN, DPI = (10, 6.25), 160  # 1600 x 1000 px
BINS = 2000  # More than the pixels of the plot width.
COLORS = ("#2a78d6", "#eb6834")
INK, MUTED, GRID, AXIS = "#1f1f1e", "#5f5e5a", "#e6e5e0", "#b5b4ae"
FONTS = (("malgun.ttf", "malgunbd.ttf"), ("NotoSansKR-VF.ttf",))


class PlotError(Exception):
    def __init__(self, code, message):
        super().__init__(message)
        self.code = code


def bad(message):
    return PlotError(BAD_INPUT, message)


def text(value, where):
    """One line without control, direction or surrogate characters."""
    if not isinstance(value, str):
        raise bad(f"{where}: 문자열이 아닙니다.")
    clean = "".join(
        " " if unicodedata.category(c) in ("Cc", "Cf", "Cs", "Zl", "Zp") else c for c in value
    )
    return " ".join(clean.split())


def numbers(value, where):
    if not isinstance(value, list):
        raise bad(f"{where}: 숫자 배열이 아닙니다.")
    out = []
    for i, v in enumerate(value):
        if type(v) not in (int, float):
            raise bad(f"{where}[{i}]: 숫자가 아닙니다.")
        try:
            v = float(v)
        except OverflowError:
            v = math.inf
        if not math.isfinite(v):
            raise bad(f"{where}[{i}]: 유한한 숫자가 아닙니다.")
        out.append(v)
    return out


def validate(raw):
    """The checked data with the keys of the contract only."""
    if not isinstance(raw, dict):
        raise bad("입력 JSON이 객체가 아닙니다.")
    for key in ("case_id", "run_id", "time_s", "signals"):
        if key not in raw:
            raise bad(f"{key}: 항목이 없습니다.")
    time = numbers(raw["time_s"], "time_s")
    if len(time) < 2:
        raise bad("time_s: 표본이 2개 이상 필요합니다.")
    for i in range(1, len(time)):
        if time[i] <= time[i - 1]:
            raise bad(f"time_s[{i}]: 시간이 증가하지 않습니다.")
    if not isinstance(raw["signals"], list) or len(raw["signals"]) != 2:
        raise bad("signals: 신호 2개가 필요합니다.")
    signals = []
    for k, item in enumerate(raw["signals"]):
        where = f"signals[{k}]"
        if not isinstance(item, dict):
            raise bad(f"{where}: 객체가 아닙니다.")
        for key in ("id", "name", "unit", "values"):
            if key not in item:
                raise bad(f"{where}.{key}: 항목이 없습니다.")
        signal = {key: text(item[key], f"{where}.{key}") for key in ("id", "name", "unit")}
        signal["values"] = numbers(item["values"], f"{where}.values")
        if len(signal["values"]) != len(time):
            raise bad(f"{where}.values: 표본 {len(signal['values'])}개가 시간 {len(time)}개와 다릅니다.")
        signals.append(signal)
    run = raw["run_id"]
    return {
        "case_id": text(raw["case_id"], "case_id"),
        "run_id": None if run is None else text(run, "run_id"),
        "time_s": time,
        "signals": signals,
    }


def load(path):
    try:
        return validate(json.loads(path.read_text(encoding="utf-8")))
    except OSError as e:
        raise bad(f"입력 파일을 읽을 수 없습니다: {e}") from e
    except (ValueError, RecursionError) as e:
        raise bad(f"입력이 올바른 UTF-8 JSON이 아닙니다: {e}") from e


def shorten(value, columns):
    """Cut a label to a width. A Korean letter takes two columns."""
    used = 0
    for i, c in enumerate(value):
        used += 2 if unicodedata.east_asian_width(c) in "WF" else 1
        if used > columns:
            return value[:i].rstrip() + "…"
    return value


def constant(low, high):
    """Whether the difference is only rounding noise."""
    return high - low <= max(abs(low), abs(high)) * 1e-9


def extremes(low, high):
    """Both values with the same decimals, about four digits of their range."""
    size = max(abs(low), abs(high))
    if size and not 1e-4 <= size < 1e7:
        return f"{low:.3e}", f"{high:.3e}"
    span = size if constant(low, high) else high - low
    decimals = min(max(3 - math.floor(math.log10(span)), 0), 6) if span else 0
    # Adding zero turns -0.0 into 0.0.
    return tuple(f"{round(v, decimals) + 0.0:,.{decimals}f}" for v in (low, high))


def caption(data):
    time = data["time_s"]
    run = f"기록 {shorten(data['run_id'], 70)}" if data["run_id"] else "미리 계산 · 저장 전"
    return f"{run} · 전체 표본 {len(time):,}개 · {time[0]:g}~{time[-1]:g} s"


def envelope(time, values, bins=BINS):
    """Fewer points for drawing: the ends and the extremes of every bin stay."""
    import numpy as np

    n = len(time)
    if n <= 4 * bins:
        return time, values
    edges = np.linspace(0, n, bins + 1).astype(int)
    keep = {0, n - 1}
    for a, b in zip(edges[:-1], edges[1:]):
        keep.add(int(a + values[a:b].argmin()))
        keep.add(int(a + values[a:b].argmax()))
    at = np.array(sorted(keep))
    return time[at], values[at]


def korean_font(manager):
    folder = Path(os.environ.get("SystemRoot", r"C:\Windows")) / "Fonts"
    for files in FONTS:
        if (folder / files[0]).is_file():
            for name in files:
                if (folder / name).is_file():
                    manager.fontManager.addfont(folder / name)
            return manager.FontProperties(fname=folder / files[0]).get_name()
    raise PlotError(NO_MODULE, "한글 글꼴(맑은 고딕 또는 Noto Sans KR)이 없습니다.")


def render(data):
    """The PNG bytes of two panels above one time axis."""
    try:
        import matplotlib
        import numpy as np
        from matplotlib import font_manager
        from matplotlib.backends.backend_agg import FigureCanvasAgg
        from matplotlib.figure import Figure
        from matplotlib.ticker import MaxNLocator, ScalarFormatter
    except ImportError as e:
        raise PlotError(
            NO_MODULE,
            f"Matplotlib을 불러올 수 없습니다({e}). matplotlib과 numpy가 설치된 Python을 선택하세요: "
            f"{sys.executable}",
        ) from e

    class Ticks(ScalarFormatter):
        """Plain numbers with a comma for thousands, as in the extremes."""

        def __init__(self):
            super().__init__(useOffset=False)
            self.set_powerlimits((-4, 7))

        def __call__(self, x, pos=None):
            whole, dot, rest = super().__call__(x, pos).partition(".")
            digits = whole.lstrip("-")
            if digits.isdecimal():
                whole = whole[:-len(digits)] + f"{int(digits):,}"
            return whole + dot + rest

    with matplotlib.rc_context():
        matplotlib.rcdefaults()  # A matplotlibrc of the user must not change the figure.
        matplotlib.rcParams.update({
            "font.family": [korean_font(font_manager), "DejaVu Sans"],
            "font.size": 10,
            "text.usetex": False,
            "text.parse_math": False,  # "$" in a name is a letter.
            "axes.unicode_minus": False,
            "agg.path.chunksize": 10000,
        })
        figure = Figure(figsize=SIZE_IN, dpi=DPI, facecolor="white", layout="constrained")
        FigureCanvasAgg(figure)
        figure.get_layout_engine().set(w_pad=0.15, h_pad=0.1, hspace=0.04)
        figure.suptitle(shorten(data["case_id"], 80) or "VMS", x=0.015, ha="left",
                        fontsize=14, fontweight="bold", color=INK)
        time = np.array(data["time_s"])
        panels = figure.subplots(2, 1, sharex=True)
        for axes, signal, color in zip(panels, data["signals"], COLORS):
            values = np.array(signal["values"])
            low, high = float(values.min()), float(values.max())
            axes.plot(*envelope(time, values), color=color, linewidth=1.5,
                      solid_joinstyle="round", zorder=3)
            if constant(low, high):  # Constant: rounding noise must not fill the panel.
                pad = abs(high) * 0.1 or 1.0
                axes.set_ylim(low - pad, high + pad)
            else:
                axes.margins(y=0.08)
                if low < 0 < high:
                    axes.axhline(0, color=AXIS, linewidth=1, zorder=2)
            unit = shorten(signal["unit"], 16)
            axes.set_title(shorten(signal["name"], 56), loc="left", fontsize=11,
                           fontweight="bold", color=INK, pad=8)
            least, most = extremes(low, high)
            axes.set_title(f"최소 {least}   최대 {most}   {unit}".rstrip(), loc="right",
                           fontsize=9, color=MUTED, pad=8)
            axes.set_ylabel(f"[{unit}]" if unit else "", color=MUTED)
            axes.yaxis.set_major_locator(MaxNLocator(nbins=5, steps=[1, 2, 2.5, 5, 10]))
            axes.yaxis.set_major_formatter(Ticks())
            axes.grid(color=GRID, linewidth=0.8)
            axes.set_axisbelow(True)
            axes.tick_params(colors=MUTED, length=0, pad=6)
            for side in ("top", "right", "left"):
                axes.spines[side].set_visible(False)
            axes.spines["bottom"].set_color(AXIS)
        figure.align_ylabels(panels)
        panels[1].set_xlim(time[0], time[-1])
        panels[1].xaxis.set_major_locator(MaxNLocator(nbins=10, steps=[1, 2, 2.5, 5, 10]))
        panels[1].xaxis.set_major_formatter(Ticks())
        panels[1].set_xlabel("시간 [s]", color=MUTED)
        figure.supxlabel(caption(data), x=0.015, ha="left", fontsize=9, color=MUTED)
        png = io.BytesIO()
        figure.savefig(png, format="png", dpi=DPI)
        return png.getvalue()


def write_png(data, path):
    png = render(data)
    with open(path, "xb") as f:  # "x" refuses a file that appeared in the meantime.
        try:
            f.write(png)
        except OSError:
            f.close()
            path.unlink(missing_ok=True)
            raise


def writer(engine):
    if engine == "matplotlib":
        return write_png
    # -I leaves the folder of the script out. At the end it cannot hide a real package.
    here = str(Path(__file__).resolve().parent)
    if here not in sys.path:
        sys.path.append(here)
    try:
        if engine == "excel":
            from plot_excel import write_excel
            return write_excel
        from plot_matlab import write_matlab
        return write_matlab
    except ImportError as e:
        raise PlotError(NO_MODULE, f"{engine} 모듈을 불러올 수 없습니다: {e}") from e


def draw(source, engine, output):
    if output.suffix != SUFFIX[engine]:
        raise bad(f"{engine}의 출력 확장자는 {SUFFIX[engine]} 이어야 합니다: {output.name}")
    if not output.parent.is_dir():
        raise bad(f"출력 폴더가 없습니다: {output.parent}")
    if os.path.lexists(output):
        raise PlotError(EXISTS, f"출력 파일이 이미 있습니다: {output}")
    data = load(source)
    try:
        writer(engine)(data, output)
    except PlotError:
        raise
    except FileExistsError as e:
        raise PlotError(EXISTS, f"출력 파일이 이미 있습니다: {output}") from e
    except ImportError as e:
        raise PlotError(NO_MODULE, f"{engine}에 필요한 패키지가 없습니다: {e}") from e
    except Exception as e:
        raise PlotError(FAILED, f"{engine} 그래프를 만들지 못했습니다: {type(e).__name__}: {e}") from e
    if not output.is_file() or output.stat().st_size == 0:
        raise PlotError(FAILED, f"{engine} 출력 파일이 만들어지지 않았습니다: {output}")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0], allow_abbrev=False)
    parser.add_argument("--input", type=Path, required=True)
    parser.add_argument("--engine", choices=SUFFIX, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args(argv)
    try:
        draw(args.input, args.engine, args.output)
    except PlotError as e:
        print(f"plot_signals: {e}", file=sys.stderr)
        return e.code
    return 0


if __name__ == "__main__":
    sys.exit(main())
