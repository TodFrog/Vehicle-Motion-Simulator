"""Write two recorded signals as an .xlsx with native, editable charts. Standard library only.

plot_signals.py checks the data and calls `write_excel`. All text goes into inline string cells, never into
formulas. The sheet 원본 holds every sample as f64. A long signal is thinned for the chart alone.
"""
import math
from pathlib import Path
import re
from xml.sax.saxutils import escape
import zipfile

MAX_ROWS = 1_048_576
MAX_TEXT = 32_767
# Above this many samples a chart shows the lowest and highest sample of each interval.
CHART_POINTS = 20_000
BLOCK = 4096
COLORS = "1F6FB5", "C2410C"
RAW, THINNED = "원본", "그래프데이터"

HEAD = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
OFFICE = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
PACKAGE = "http://schemas.openxmlformats.org/package/2006"
SHEET = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
DRAWING = "http://schemas.openxmlformats.org/drawingml/2006"
TYPE = "application/vnd.openxmlformats-officedocument"
# Excel cannot store these characters.
FORBIDDEN = re.compile("[\x00-\x08\x0b\x0c\x0e-\x1f\ud800-\udfff￾￿]")
NORMAL, TITLE, HEADER = range(3)


def clean(text):
    return escape(FORBIDDEN.sub("�", str(text)))


def number(value):
    value = float(value)
    if not math.isfinite(value):
        raise ValueError("유한하지 않은 값은 Excel에 저장할 수 없습니다.")
    return repr(value)


def text_cell(ref, text, style=NORMAL):
    if len(str(text)) > MAX_TEXT:
        raise ValueError("Excel 셀에 넣기에는 너무 긴 이름입니다.")
    # Excel reads _x0041_ in a cell as an escaped character.
    text = re.sub(r"_(?=x[0-9A-Fa-f]{4}_)", "_x005F_", clean(text))
    return f'<c r="{ref}" s="{style}" t="inlineStr"><is><t xml:space="preserve">{text}</t></is></c>'


def label(signal):
    return f"{signal['name']} ({signal['unit']})" if signal["unit"] else signal["name"]


def thin(values, limit):
    """Indices of the first, the last and the lowest and highest sample of each interval."""
    count = len(values)
    if count <= limit:
        return range(count)
    buckets = limit // 2 - 1
    kept = {0, count - 1}
    for i in range(buckets):
        part = range(i * count // buckets, (i + 1) * count // buckets)
        kept.add(min(part, key=values.__getitem__))
        kept.add(max(part, key=values.__getitem__))
    return sorted(kept)


def table(names, columns):
    """The parts of a worksheet with a header and columns that may differ in length."""
    letters = "ABCDEFGH"[:len(columns)]
    yield (f'{HEAD}<worksheet xmlns="{SHEET}"><sheetViews><sheetView workbookViewId="0">'
           '<pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/></sheetView></sheetViews>'
           f'<cols><col min="1" max="{len(columns)}" width="24" customWidth="1"/></cols><sheetData><row r="1">')
    yield "".join(text_cell(f"{a}1", name, HEADER) for a, name in zip(letters, names)) + "</row>"
    rows = max(map(len, columns))
    for start in range(0, rows, BLOCK):
        lines = []
        for i in range(start, min(start + BLOCK, rows)):
            cells = "".join(f'<c r="{a}{i + 2}"><v>{number(c[i])}</v></c>'
                            for a, c in zip(letters, columns) if i < len(c))
            lines.append(f'<row r="{i + 2}">{cells}</row>')
        yield "".join(lines)
    yield "</sheetData></worksheet>"


def record(data):
    """Tells runs of the same input apart."""
    return f"기록 {data['run_id']}" if data["run_id"] else "미리 계산 · 저장 전"


def front(data):
    return (f'{HEAD}<worksheet xmlns="{SHEET}" xmlns:r="{OFFICE}"><sheetPr><pageSetUpPr fitToPage="1"/></sheetPr>'
            '<sheetViews><sheetView showGridLines="0" tabSelected="1" workbookViewId="0"/></sheetViews><sheetData>'
            f'<row r="1">{text_cell("A1", data["case_id"], TITLE)}</row>'
            f'<row r="2">{text_cell("A2", record(data))}</row></sheetData>'
            '<pageSetup paperSize="9" orientation="landscape"/><drawing r:id="rId1"/></worksheet>')


def info(data, thinned):
    time = data["time_s"]
    rows = [("시험", data["case_id"]), ("저장 여부", "저장된 기록" if data["run_id"] else "미리 계산 · 저장 전"),
            ("기록 ID", data["run_id"] or "없음"), ("표본 수", len(time)),
            ("시작 시각 (s)", time[0]), ("마지막 시각 (s)", time[-1])]
    rows += [(f"신호 {i}", f"{label(s)} [{s['id']}]") for i, s in enumerate(data["signals"], 1)]
    rows += [("원본 값", f"‘{RAW}’ 시트에 모든 표본을 배정밀도로 저장했습니다. Excel 화면은 15자리까지 표시합니다."),
             ("차트", f"‘{THINNED}’ 시트의 구간별 최솟값과 최댓값을 표시합니다. 원본을 고쳐도 차트는 바뀌지 않습니다."
              if thinned else f"‘{RAW}’ 시트의 모든 표본을 표시합니다.")]
    body = ""
    for r, (name, value) in enumerate(rows, 1):
        cell = text_cell(f"B{r}", value) if isinstance(value, str) else f'<c r="B{r}"><v>{number(value)}</v></c>'
        body += f'<row r="{r}">{text_cell(f"A{r}", name, HEADER)}{cell}</row>'
    return (f'{HEAD}<worksheet xmlns="{SHEET}"><cols><col min="1" max="1" width="18" customWidth="1"/>'
            f'<col min="2" max="2" width="90" customWidth="1"/></cols><sheetData>{body}</sheetData></worksheet>')


def rich(text, size, bold):
    text = " ".join(clean(text).split())
    return ('<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:pPr>'
            f'<a:defRPr sz="{size}" b="{bold}"/></a:pPr><a:r><a:rPr lang="ko-KR" sz="{size}" b="{bold}"/>'
            f'<a:t>{text}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title>')


def source(tag, sheet, column, values):
    points = "".join(f'<c:pt idx="{i}"><c:v>{number(v)}</c:v></c:pt>' for i, v in enumerate(values))
    return (f"<c:{tag}><c:numRef><c:f>'{sheet}'!${column}$2:${column}${len(values) + 1}</c:f><c:numCache>"
            f'<c:formatCode>General</c:formatCode><c:ptCount val="{len(values)}"/>{points}'
            f"</c:numCache></c:numRef></c:{tag}>")


def axis(own, other, side, title, limits=""):
    grid = '<c:majorGridlines><c:spPr><a:ln w="6350"><a:solidFill><a:srgbClr val="E1E5EA"/></a:solidFill></a:ln>' \
           "</c:spPr></c:majorGridlines>"
    return (f'<c:valAx><c:axId val="{own}"/><c:scaling><c:orientation val="minMax"/>{limits}</c:scaling>'
            f'<c:delete val="0"/><c:axPos val="{side}"/>{grid}{rich(title, 1000, 0)}'
            '<c:numFmt formatCode="General" sourceLinked="0"/><c:majorTickMark val="out"/>'
            '<c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:spPr><a:ln w="9525"><a:solidFill>'
            '<a:srgbClr val="7B8794"/></a:solidFill></a:ln></c:spPr>'
            f'<c:crossAx val="{other}"/><c:crosses val="min"/></c:valAx>')


def chart(signal, color, sheet, columns, header, time, values):
    """One scatter chart that reads its points from the cells."""
    name = clean(label(signal))
    limits = (f'<c:max val="{number(time[-1])}"/><c:min val="{number(time[0])}"/>' if time[0] < time[-1] else "")
    # A single sample has no line.
    marker = '<c:symbol val="none"/>' if len(values) > 1 else '<c:symbol val="circle"/><c:size val="7"/>'
    return (f'{HEAD}<c:chartSpace xmlns:c="{DRAWING}/chart" xmlns:a="{DRAWING}/main" xmlns:r="{OFFICE}">'
            f'<c:roundedCorners val="0"/><c:chart>{rich(signal["name"], 1300, 1)}<c:autoTitleDeleted val="0"/>'
            '<c:plotArea><c:layout/><c:scatterChart><c:scatterStyle val="lineMarker"/><c:varyColors val="0"/>'
            f"<c:ser><c:idx val=\"0\"/><c:order val=\"0\"/><c:tx><c:strRef><c:f>'{sheet}'!${header}$1</c:f>"
            f'<c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>{name}</c:v></c:pt></c:strCache></c:strRef></c:tx>'
            f'<c:spPr><a:ln w="19050" cap="rnd"><a:solidFill><a:srgbClr val="{color}"/></a:solidFill><a:round/></a:ln>'
            f"</c:spPr><c:marker>{marker}</c:marker>{source('xVal', sheet, columns[0], time)}"
            f'{source("yVal", sheet, columns[1], values)}<c:smooth val="0"/></c:ser>'
            f'<c:axId val="1001"/><c:axId val="1002"/></c:scatterChart>{axis(1001, 1002, "b", "시간 (s)", limits)}'
            f'{axis(1002, 1001, "l", label(signal))}</c:plotArea><c:plotVisOnly val="0"/><c:dispBlanksAs val="gap"/>'
            "</c:chart></c:chartSpace>")


def drawing(count):
    frames = ""
    for i in range(count):
        frames += (f"<xdr:oneCellAnchor><xdr:from><xdr:col>0</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{3 + 19 * i}"
                   '</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:ext cx="9144000" cy="3238500"/>'
                   f'<xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr id="{i + 2}" name="그래프 {i + 1}"/>'
                   '<xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/>'
                   f'</xdr:xfrm><a:graphic><a:graphicData uri="{DRAWING}/chart"><c:chart xmlns:c="{DRAWING}/chart" '
                   f'r:id="rId{i + 1}"/></a:graphicData></a:graphic></xdr:graphicFrame><xdr:clientData/>'
                   "</xdr:oneCellAnchor>")
    return (f'{HEAD}<xdr:wsDr xmlns:xdr="{DRAWING}/spreadsheetDrawing" xmlns:a="{DRAWING}/main" '
            f'xmlns:r="{OFFICE}">{frames}</xdr:wsDr>')


def styles():
    font = '<name val="맑은 고딕"/><family val="2"/>'
    return (f'{HEAD}<styleSheet xmlns="{SHEET}"><fonts count="3"><font><sz val="11"/>{font}</font>'
            f'<font><b/><sz val="14"/>{font}</font><font><b/><sz val="11"/>{font}</font></fonts>'
            '<fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/>'
            '</fill><fill><patternFill patternType="solid"><fgColor rgb="FFE8EDF3"/></patternFill></fill></fills>'
            '<borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders>'
            '<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>'
            '<cellXfs count="3"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>'
            '<xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/>'
            '<xf numFmtId="0" fontId="2" fillId="2" borderId="0" xfId="0" applyFont="1" applyFill="1"/></cellXfs>'
            '<cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>')


def relations(*targets):
    items = "".join(f'<Relationship Id="rId{i}" Type="{OFFICE}/{kind}" Target="{target}"/>'
                    for i, (kind, target) in enumerate(targets, 1))
    return f'{HEAD}<Relationships xmlns="{PACKAGE}/relationships">{items}</Relationships>'


def parts(data):
    """Every file of the package as its name and pieces of text."""
    time, signals = data["time_s"], data["signals"]
    if not time or any(len(s["values"]) != len(time) for s in signals):
        raise ValueError("시간과 신호의 표본 수가 다르거나 표본이 없습니다.")
    if len(time) + 1 > MAX_ROWS:
        raise ValueError(f"표본이 {len(time):,}개입니다. Excel 시트에는 {MAX_ROWS - 1:,}개까지 저장할 수 있습니다.")
    thinned = len(time) > CHART_POINTS
    names = ["시간 (s)", *map(label, signals)]
    sheets = [("그래프", [front(data)]), (RAW, table(names, [time, *(s["values"] for s in signals)]))]
    charts, shown_names, shown = [], [], []
    for i, signal in enumerate(signals):
        values = signal["values"]
        if thinned:
            kept = thin(values, CHART_POINTS)
            pair = [time[k] for k in kept], [values[k] for k in kept]
            letters = "ABCDEFGH"[2 * i:2 * i + 2]
            shown_names += [names[0], names[i + 1]]
            shown += pair
        else:
            pair, letters = (time, values), "A" + "BCDEFGH"[i]
        charts.append(chart(signal, COLORS[i % len(COLORS)], THINNED if thinned else RAW, letters, letters[1], *pair))
    if thinned:
        sheets.append((THINNED, table(shown_names, shown)))
    sheets.append(("정보", [info(data, thinned)]))

    overrides = [("xl/workbook.xml", "spreadsheetml.sheet.main"), ("xl/styles.xml", "spreadsheetml.styles"),
                 ("xl/drawings/drawing1.xml", "drawing")]
    overrides += [(f"xl/worksheets/sheet{i}.xml", "spreadsheetml.worksheet") for i in range(1, len(sheets) + 1)]
    overrides += [(f"xl/charts/chart{i}.xml", "drawingml.chart") for i in range(1, len(charts) + 1)]
    types = "".join(f'<Override PartName="/{name}" ContentType="{TYPE}.{kind}+xml"/>' for name, kind in overrides)
    yield "[Content_Types].xml", [
        f'{HEAD}<Types xmlns="{PACKAGE}/content-types"><Default Extension="rels" '
        f'ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
        f'<Default Extension="xml" ContentType="application/xml"/>{types}</Types>']
    yield "_rels/.rels", [relations(("officeDocument", "xl/workbook.xml"))]
    tabs = "".join(f'<sheet name="{name}" sheetId="{i}" r:id="rId{i}"/>' for i, (name, _) in enumerate(sheets, 1))
    yield "xl/workbook.xml", [f'{HEAD}<workbook xmlns="{SHEET}" xmlns:r="{OFFICE}"><bookViews><workbookView/>'
                              f"</bookViews><sheets>{tabs}</sheets></workbook>"]
    yield "xl/_rels/workbook.xml.rels", [relations(
        *(("worksheet", f"worksheets/sheet{i}.xml") for i in range(1, len(sheets) + 1)), ("styles", "styles.xml"))]
    yield "xl/styles.xml", [styles()]
    for i, (_, pieces) in enumerate(sheets, 1):
        yield f"xl/worksheets/sheet{i}.xml", pieces
    yield "xl/worksheets/_rels/sheet1.xml.rels", [relations(("drawing", "../drawings/drawing1.xml"))]
    yield "xl/drawings/drawing1.xml", [drawing(len(charts))]
    yield "xl/drawings/_rels/drawing1.xml.rels", [
        relations(*(("chart", f"../charts/chart{i}.xml") for i in range(1, len(charts) + 1)))]
    for i, text in enumerate(charts, 1):
        yield f"xl/charts/chart{i}.xml", [text]


def write_excel(data: dict, path: Path):
    """Create `path`. An existing file stays as it is and raises FileExistsError."""
    path = Path(path)
    with open(path, "xb") as file:
        try:
            with zipfile.ZipFile(file, "w", zipfile.ZIP_DEFLATED, compresslevel=3) as package:
                for name, pieces in parts(data):
                    item = zipfile.ZipInfo(name)
                    item.compress_type = zipfile.ZIP_DEFLATED
                    with package.open(item, "w") as part:
                        for piece in pieces:
                            part.write(piece.encode("utf-8"))
        except BaseException:
            file.close()
            path.unlink()
            raise
