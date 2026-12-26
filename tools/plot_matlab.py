"""Write two recorded signals as a MATLAB script that holds its own data. Standard library only.

plot_signals.py checks the data and calls `write_matlab`. The script needs MATLAB R2020b or later and no toolbox. It opens
a figure, or saves figure.png in the current folder if the variable vms_png is true. Text from the data only
appears inside single quotes, where MATLAB knows no escape but the doubled quote.
"""
import math
from pathlib import Path

# MATLAB reads several small arrays faster than one large array.
BLOCK = 1000
COLORS = "[0.122 0.435 0.710]", "[0.761 0.255 0.047]"

START = """\
% Vehicle Motion Simulator 신호 그래프
% 실행하면 그래프 창이 열린다. MATLAB R2020b 이상이 필요하고 툴박스는 필요 없다.
% PNG 저장: vms_png = true; run('vms_plot.m')
"""
DRAW = """\
vms_save = exist('vms_png', 'var') && isequal(vms_png, true);
if vms_save && isfile('figure.png')
    error('vms:exists', '%s', 'figure.png 파일이 이미 있습니다.');
end
vms_figure = figure('Name', [vms_title ' - ' vms_run], 'NumberTitle', 'off', 'Color', 'w', ...
    'Visible', matlab.lang.OnOffSwitchState(~vms_save), 'Units', 'pixels', 'Position', [100 100 1100 720]);
if isprop(vms_figure, 'Theme')
    theme(vms_figure, 'light');
end
vms_layout = tiledlayout(vms_figure, numel(vms_names), 1, 'TileSpacing', 'compact', 'Padding', 'compact');
title(vms_layout, vms_title, 'Interpreter', 'none', 'FontName', vms_font, 'FontWeight', 'bold');
subtitle(vms_layout, vms_run, 'Interpreter', 'none', 'FontName', vms_font);
vms_axes = gobjects(numel(vms_names), 1);
for vms_i = 1:numel(vms_names)
    vms_axes(vms_i) = nexttile(vms_layout);
    vms_line = plot(vms_axes(vms_i), vms_data(:, 1), vms_data(:, vms_i + 1), ...
        'Color', vms_colors(vms_i, :), 'LineWidth', 1.4);
    if size(vms_data, 1) == 1
        vms_line.Marker = 'o';
    end
    grid(vms_axes(vms_i), 'on');
    set(vms_axes(vms_i), 'FontName', vms_font, 'TickLabelInterpreter', 'none');
    title(vms_axes(vms_i), vms_names{vms_i}, 'Interpreter', 'none');
    xlabel(vms_axes(vms_i), '시간 (s)', 'Interpreter', 'none');
    ylabel(vms_axes(vms_i), vms_labels{vms_i}, 'Interpreter', 'none');
end
linkaxes(vms_axes, 'x');
if vms_data(1, 1) < vms_data(end, 1)
    xlim(vms_axes(1), vms_data([1 end], 1).');
end
if vms_save
    exportgraphics(vms_figure, 'figure.png', 'Resolution', 150);
    close(vms_figure);
end
"""


def quoted(text):
    """A MATLAB char literal on one line."""
    text = "".join(c if c.isprintable() else " " for c in str(text))
    return "'" + text.replace("'", "''") + "'"


def number(value):
    value = float(value)
    if not math.isfinite(value):
        raise ValueError("유한하지 않은 값은 MATLAB 스크립트에 저장할 수 없습니다.")
    return repr(value)


def record(data):
    """Tells runs of the same input apart."""
    return f"기록 {data['run_id']}" if data["run_id"] else "미리 계산 · 저장 전"


def pieces(data):
    time, signals = data["time_s"], data["signals"]
    if not time or any(len(s["values"]) != len(time) for s in signals):
        raise ValueError("시간과 신호의 표본 수가 다르거나 표본이 없습니다.")
    labels = [f"{s['name']} ({s['unit']})" if s["unit"] else s["name"] for s in signals]
    yield START
    yield f"\nvms_title = {quoted(data['case_id'])};\nvms_run = {quoted(record(data))};\n"
    yield f"vms_names = {{{', '.join(quoted(s['name']) for s in signals)}}};\n"
    yield f"vms_labels = {{{', '.join(map(quoted, labels))}}};\n"
    yield f"vms_colors = [{'; '.join(COLORS[i % len(COLORS)] for i in range(len(signals)))}];\n"
    yield "vms_font = 'Malgun Gothic';\n\n% 열: 시간 (s), 이어서 vms_labels 순서의 신호. 모든 표본이 들어 있다.\n"
    yield f"vms_data = zeros({len(time)}, {len(signals) + 1});\n"
    columns = [time, *(s["values"] for s in signals)]
    for start in range(0, len(time), BLOCK):
        rows = zip(*(c[start:start + BLOCK] for c in columns))
        body = "\n".join(", ".join(map(number, row)) for row in rows)
        yield f"vms_data({start + 1}:{min(start + BLOCK, len(time))}, :) = [\n{body}\n];\n"
    yield "\n" + DRAW


def write_matlab(data: dict, path: Path):
    """Create `path`. An existing file stays as it is and raises FileExistsError."""
    path = Path(path)
    with open(path, "x", encoding="utf-8", newline="\n") as file:
        try:
            file.writelines(pieces(data))
        except BaseException:
            file.close()
            path.unlink()
            raise
