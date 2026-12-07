"""XL_CHART_TYPE takes python-pptx's members and values for the line and scatter families, and
Presentation.validate gives the verdict `oxoffice pptx validate` gives on the same file."""

import io
import re
import tempfile
import warnings
import zipfile
from pathlib import Path

import pytest

import oxoffice.docx as oxdocx
import oxoffice.pptx as oxpptx
from oxoffice.pptx import XL_CHART_TYPE, CategoryChartData, XyChartData

CORPUS = Path(__file__).resolve().parents[3] / "tests" / "corpus" / "files"

PYTHON_PPTX_VALUES = {
    "LINE": 4,
    "LINE_MARKERS": 65,
    "LINE_MARKERS_STACKED": 66,
    "LINE_MARKERS_STACKED_100": 67,
    "LINE_STACKED": 63,
    "LINE_STACKED_100": 64,
    "XY_SCATTER": -4169,
    "XY_SCATTER_LINES": 74,
    "XY_SCATTER_LINES_NO_MARKERS": 75,
    "XY_SCATTER_SMOOTH": 72,
    "XY_SCATTER_SMOOTH_NO_MARKERS": 73,
}


def category_data():
    data = CategoryChartData()
    data.categories = ["a", "b", "c"]
    data.add_series("S", (1.0, 3.0, 2.0))
    return data


def xy_data():
    data = XyChartData()
    series = data.add_series("S")
    for x, y in ((1, 2), (2, 4), (3, 3)):
        series.add_data_point(x, y)
    return data


def test_the_enum_carries_python_pptx_members_and_values():
    for name, value in PYTHON_PPTX_VALUES.items():
        assert int(getattr(XL_CHART_TYPE, name)) == value, name
        assert int(getattr(oxdocx.XL_CHART_TYPE, name)) == value, name


@pytest.mark.parametrize("name", sorted(PYTHON_PPTX_VALUES))
def test_a_chart_reads_back_as_the_member_it_was_added_as(name):
    member = getattr(XL_CHART_TYPE, name)
    prs = oxpptx.Presentation()
    slide = prs.slides.add_slide(prs.slide_layouts[6])
    data = xy_data() if name.startswith("XY") else category_data()
    frame = slide.shapes.add_chart(member, 0, 0, 4_000_000, 3_000_000, data)
    assert frame.chart.chart_type == member
    reopened = oxpptx.Presentation.from_bytes(save_bytes(prs))
    chart = next(shape for shape in reopened.slides[0].shapes if shape.has_chart).chart
    assert chart.chart_type == member
    xml = chart_xml(save_bytes(prs))
    assert ('<c:marker><c:symbol val="none"/></c:marker>' in xml) == ("NO_MARKERS" in name or name in (
        "LINE", "LINE_STACKED", "LINE_STACKED_100"))
    assert ('<a:ln w="47625"><a:noFill/></a:ln>' in xml) == (name == "XY_SCATTER")


@pytest.mark.parametrize("name", sorted(PYTHON_PPTX_VALUES))
def test_word_charts_follow_the_same_members(name):
    member = getattr(oxdocx.XL_CHART_TYPE, name)
    doc = oxdocx.Document()
    if name.startswith("XY"):
        data = oxdocx.XyChartData()
        data.add_series("S").add_data_point(1, 2)
    else:
        data = oxdocx.CategoryChartData()
        data.categories = ["a", "b"]
        data.add_series("S", (1.0, 2.0))
    doc.add_chart(member, data, 3_000_000, 2_000_000)
    assert [chart.chart_type for chart in doc.charts] == [PYTHON_PPTX_VALUES[name]]


def save_bytes(prs):
    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder) / "deck.pptx"
        prs.save(path)
        return path.read_bytes()


def chart_xml(data):
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        name = next(n for n in archive.namelist() if n.startswith("ppt/charts/chart"))
        return archive.read(name).decode()


def test_validate_reports_a_fault_of_the_stored_xml_as_the_command_line_does(tmp_path):
    prs = oxpptx.Presentation()
    slide = prs.slides.add_slide(prs.slide_layouts[6])
    slide.shapes.add_table(2, 2, 0, 0, 4_572_000, 914_400)
    original = save_bytes(prs)
    assert prs.validate() == ()
    broken = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(original)) as source, zipfile.ZipFile(broken, "w") as target:
        for item in source.infolist():
            content = source.read(item.filename)
            if item.filename == "ppt/slides/slide1.xml":
                text = content.decode()
                start = text.index("<a:gridCol")
                end = text.index("/>", start) + 2
                content = (text[:start] + text[end:]).encode()
            target.writestr(item, content)
    path = tmp_path / "broken.pptx"
    path.write_bytes(broken.getvalue())
    issues = oxpptx.Presentation(path).validate()
    assert issues, "the stored check finds the table grid fault"


LONG = ("This sentence is long enough to run well past the edges of a small text box when it is set at the "
        "default size, so that the text must shrink to fit inside it. ") * 2


def test_text_to_fit_shape_writes_the_font_scale_of_that_frame_only():
    from oxoffice.pptx import MSO_AUTO_SIZE

    prs = oxpptx.Presentation()
    slide = prs.slides.add_slide(prs.slide_layouts[6])
    frames = []
    for _ in range(2):
        box = slide.shapes.add_textbox(500_000, 500_000, 3_000_000, 900_000)
        box.text_frame.text = LONG
        frames.append(box.text_frame)
    frames[0].auto_size = MSO_AUTO_SIZE.TEXT_TO_FIT_SHAPE
    frames[1].auto_size = MSO_AUTO_SIZE.NONE
    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder) / "deck.pptx"
        prs.save(path)
        with zipfile.ZipFile(path) as archive:
            xml = archive.read("ppt/slides/slide1.xml").decode()
    assert xml.count("fontScale=") == 1
    scale = int(xml.split('fontScale="')[1].split('"')[0])
    assert 25_000 <= scale < 100_000


def test_the_setter_measures_layout_and_master_frames_and_keeps_the_flag_of_one_no_slide_shows():
    from oxoffice.pptx import MSO_AUTO_SIZE

    prs = oxpptx.Presentation()
    # A layout no slide shows has nothing to measure on: the flag alone, and a warning, never an error.
    frame = prs.slide_layouts[0].placeholders[0].text_frame
    with pytest.warns(UserWarning, match="no slide shows"):
        frame.auto_size = MSO_AUTO_SIZE.TEXT_TO_FIT_SHAPE
    assert frame.auto_size == MSO_AUTO_SIZE.TEXT_TO_FIT_SHAPE
    # A layout and a master a slide shows are measured on it: the flag and the scale.
    prs.slides.add_slide(prs.slide_layouts[1])
    with warnings.catch_warnings(record=True) as caught:
        warnings.simplefilter("always")
        prs.slide_layouts[1].placeholders[0].text_frame.auto_size = MSO_AUTO_SIZE.TEXT_TO_FIT_SHAPE
        prs.slide_master.placeholders[0].text_frame.auto_size = MSO_AUTO_SIZE.TEXT_TO_FIT_SHAPE
    flag_only = [str(w.message) for w in caught if "only the flag" in str(w.message) or "no slide" in str(w.message)]
    assert not flag_only, flag_only
    for frame in (prs.slide_layouts[1].placeholders[0].text_frame, prs.slide_master.placeholders[0].text_frame):
        assert frame.auto_size == MSO_AUTO_SIZE.TEXT_TO_FIT_SHAPE
        assert 'fontScale="' in frame.element.xml, frame.element.xml


def test_the_setter_warns_when_it_measured_a_font_with_a_stand_in():
    from oxoffice.pptx import MSO_AUTO_SIZE

    prs = oxpptx.Presentation()
    slide = prs.slides.add_slide(prs.slide_layouts[6])
    box = slide.shapes.add_textbox(500_000, 500_000, 3_000_000, 900_000)
    box.text_frame.text = LONG
    box.text_frame.paragraphs[0].runs[0].font.name = "NoSuchFace Pro 123"
    with pytest.warns(UserWarning, match="NoSuchFace Pro 123"):
        box.text_frame.auto_size = MSO_AUTO_SIZE.TEXT_TO_FIT_SHAPE


def test_the_setter_says_nothing_of_a_metric_clone_so_a_default_deck_never_raises_under_warnings_as_errors():
    from oxoffice.pptx import MSO_AUTO_SIZE

    prs = oxpptx.Presentation()
    slide = prs.slides.add_slide(prs.slide_layouts[1])
    # Calibri, and the body's Arial bullets, measured with Carlito and Liberation Sans: they measure the same.
    body = slide.shapes[1].text_frame
    body.text = LONG
    box = slide.shapes.add_textbox(500_000, 500_000, 3_000_000, 900_000)
    box.text_frame.text = LONG
    with warnings.catch_warnings():
        warnings.simplefilter("error")
        box.text_frame.auto_size = MSO_AUTO_SIZE.TEXT_TO_FIT_SHAPE
        body.auto_size = MSO_AUTO_SIZE.TEXT_TO_FIT_SHAPE
    assert 'fontScale="' in box.text_frame.element.xml
    assert 'fontScale="' in body.element.xml


def test_the_setter_says_an_approximate_font_the_same_way_whatever_the_frame():
    from oxoffice.pptx import MSO_AUTO_SIZE

    prs = oxpptx.Presentation()
    slide = prs.slides.add_slide(prs.slide_layouts[6])
    frames = []
    for row in range(5):
        box = slide.shapes.add_textbox(500_000, 500_000 + row * 1_000_000, 3_000_000, 900_000)
        box.text_frame.text = LONG
        box.text_frame.paragraphs[0].runs[0].font.name = "Aptos"
        frames.append(box.text_frame)
    with warnings.catch_warnings(record=True) as caught:
        warnings.simplefilter("always")
        for frame in frames:
            frame.auto_size = MSO_AUTO_SIZE.TEXT_TO_FIT_SHAPE
    # One message for the five frames: Python's default filter shows it once for this line.
    aptos = [str(w.message) for w in caught if "Aptos" in str(w.message)]
    assert len(aptos) == 5 and len(set(aptos)) == 1, aptos
    assert "text frame" not in aptos[0]


def test_the_setter_writes_the_flag_alone_with_a_warning_for_a_frame_in_a_group_that_maps_nowhere(tmp_path):
    from oxoffice.pptx import MSO_AUTO_SIZE

    prs = oxpptx.Presentation()
    slide = prs.slides.add_slide(prs.slide_layouts[6])
    slide.shapes.add_group_shape().shapes.add_textbox(500_000, 500_000, 1_000_000, 300_000).text_frame.text = LONG
    rewritten = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(save_bytes(prs))) as source, zipfile.ZipFile(rewritten, "w") as target:
        for item in source.infolist():
            data = source.read(item)
            if item.filename == "ppt/slides/slide1.xml":
                # A group whose child extent is zero, as real files have: its transform maps the text box nowhere.
                data = re.sub(rb'<a:chExt cx="\d+" cy="\d+"/>', b'<a:chExt cx="0" cy="0"/>', data, count=1)
            target.writestr(item, data)
    path = tmp_path / "deck.pptx"
    path.write_bytes(rewritten.getvalue())
    prs = oxpptx.Presentation(path)
    frame = prs.slides[0].shapes[0].shapes[0].text_frame
    with pytest.warns(UserWarning, match="group transform: the text was not measured, so only the flag is written"):
        frame.auto_size = MSO_AUTO_SIZE.TEXT_TO_FIT_SHAPE
    assert "<a:normAutofit/>" in frame.element.xml and "fontScale" not in frame.element.xml


def test_a_text_too_long_for_its_fonts_to_be_checked_is_measured_all_the_same():
    from oxoffice.pptx import MSO_AUTO_SIZE

    prs = oxpptx.Presentation()
    slide = prs.slides.add_slide(prs.slide_layouts[6])
    # A hundred sentences, in a box tall enough for them at full size: the first scale fits, the test stays quick.
    box = slide.shapes.add_textbox(0, 0, prs.slide_width, 200_000_000)
    box.text_frame.text = LONG * 50
    with pytest.warns(UserWarning, match="too long for its fonts to be checked"):
        box.text_frame.auto_size = MSO_AUTO_SIZE.TEXT_TO_FIT_SHAPE
    assert 'fontScale="' in box.text_frame.element.xml
    result = prs.refresh_autofit()
    assert any("too long for its fonts" in d for update in result.updates for d in update.diagnostics)
    assert prs.fit_report().frames
    box.text_frame.fit_text()


def test_text_that_fits_at_no_scale_gets_the_smallest_scale_from_the_setter_and_from_refresh_autofit():
    from oxoffice.pptx import MSO_AUTO_SIZE

    prs = oxpptx.Presentation()
    slide = prs.slides.add_slide(prs.slide_layouts[6])
    box = slide.shapes.add_textbox(500_000, 500_000, 1_000_000, 300_000)
    box.text_frame.text = LONG * 2
    with pytest.warns(UserWarning, match="smallest scale"):
        box.text_frame.auto_size = MSO_AUTO_SIZE.TEXT_TO_FIT_SHAPE
    result = prs.refresh_autofit()
    assert any("smallest scale" in d for update in result.updates for d in update.diagnostics)
    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder) / "deck.pptx"
        prs.save(path)
        with zipfile.ZipFile(path) as archive:
            xml = archive.read("ppt/slides/slide1.xml").decode()
    assert 'fontScale="25000"' in xml


def test_the_setter_writes_the_flag_alone_with_a_warning_when_the_measure_refuses_the_slide(tmp_path):
    from oxoffice.pptx import MSO_AUTO_SIZE

    prs = oxpptx.Presentation()
    slide = prs.slides.add_slide(prs.slide_layouts[6])
    for top in (500_000, 2_000_000):
        slide.shapes.add_textbox(500_000, top, 1_000_000, 300_000).text_frame.text = LONG
    rewritten = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(save_bytes(prs))) as source, zipfile.ZipFile(rewritten, "w") as target:
        for item in source.infolist():
            data = source.read(item)
            if item.filename == "ppt/slides/slide1.xml":
                # Two shapes that share an ID, as real files have: the measure refuses the slide.
                data = data.replace(b'<p:cNvPr id="3"', b'<p:cNvPr id="2"', 1)
            target.writestr(item, data)
    path = tmp_path / "deck.pptx"
    path.write_bytes(rewritten.getvalue())
    prs = oxpptx.Presentation(path)
    frame = prs.slides[0].shapes[0].text_frame
    with pytest.warns(UserWarning, match="only the flag is written"):
        frame.auto_size = MSO_AUTO_SIZE.TEXT_TO_FIT_SHAPE
    assert frame.auto_size == MSO_AUTO_SIZE.TEXT_TO_FIT_SHAPE
    # Read in memory: a debug build refuses to save an edited slide whose shapes share an ID.
    assert "<a:normAutofit/>" in frame.element.xml and "fontScale" not in frame.element.xml


def test_replace_data_on_an_xy_chart_takes_whole_number_x_values():
    prs = oxpptx.Presentation()
    slide = prs.slides.add_slide(prs.slide_layouts[6])
    first = XyChartData()
    first.add_series("S").add_data_point(1.5, 2)
    chart = slide.shapes.add_chart(XL_CHART_TYPE.XY_SCATTER_LINES, 0, 0, 4_000_000, 3_000_000, first).chart
    again = XyChartData()
    series = again.add_series("S")
    for x, y in ((1, 2), (2, 4), (3, 3)):
        series.add_data_point(x, y)
    chart.replace_data(again)
    assert [float(x) for x in chart.categories] == [1.0, 2.0, 3.0]
