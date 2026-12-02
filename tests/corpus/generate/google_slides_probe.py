"""A probe deck for Google Slides: what it drops or shows differently, written for
`Presentation::compatibility_report(CompatibilityTarget::GoogleSlides)`.

    python3 tests/corpus/generate/google_slides_probe.py probe.pptx

Upload the deck to Google Drive with conversion to Google Slides, then
export it as PDF (the pictures and effects) and as .pptx (the comments Google
kept are those it writes back, as classic comments); see the corpus README,
"Opened in Google Slides". Built on files/authored/deck.pptx: slide 1 gets
modern comments (a thread with a reply, a resolved one), slide 2 classic ones
(a reply through p15:threadingInfo), and each slide after slide 4 holds one
probe, its title saying which: EMF and WMF pictures, equations with and
without a fallback picture, soft edges, glow, reflection, a shadow, an
artistic effect, and soft edges and glow on a shape. The EMF, WMF and
fallback pictures are drawn by LibreOffice (soffice) from SVG.

Standard library only, Python 3.11 or later, and soffice.
"""
import pathlib
import subprocess
import tempfile
import re
import sys
import zipfile

BASE = str(pathlib.Path(__file__).resolve().parents[1] / "files" / "authored" / "deck.pptx")
OUT = sys.argv[1]
SHAPE_SVG = ('<svg xmlns="http://www.w3.org/2000/svg" width="400" height="300" viewBox="0 0 400 300">'
             '<rect width="400" height="300" fill="#ffd"/><circle cx="200" cy="150" r="110" fill="#c22"/>'
             '<text x="200" y="170" font-size="64" text-anchor="middle" fill="#fff" font-family="Arial">VEC</text></svg>')
EQUATION_SVG = ('<svg xmlns="http://www.w3.org/2000/svg" width="600" height="120" viewBox="0 0 600 120">'
                '<rect width="600" height="120" fill="#fff"/><text x="300" y="80" font-size="56" text-anchor="middle" '
                'fill="#03c" font-family="Times New Roman" font-style="italic">FALLBACK x²+1</text></svg>')
ASSETS = tempfile.mkdtemp(prefix="oxoffice-slides-probe-")
pathlib.Path(ASSETS, "shape.svg").write_text(SHAPE_SVG)
pathlib.Path(ASSETS, "eq.svg").write_text(EQUATION_SVG)
for name, kind in (("shape.svg", "emf"), ("shape.svg", "wmf"), ("eq.svg", "png")):
    subprocess.run(["soffice", "--headless", "--convert-to", kind, "--outdir", ASSETS, f"{ASSETS}/{name}"],
                   check=True, capture_output=True)
NS = ('xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" '
      'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" '
      'xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" '
      'xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" '
      'xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main"')
HEAD = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
R = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
IMAGE = f"{R}/image"
P188 = "http://schemas.microsoft.com/office/powerpoint/2018/8/main"

src = zipfile.ZipFile(BASE)
parts = {n: src.read(n) for n in src.namelist()}
ct = parts["[Content_Types].xml"].decode()
pres = parts["ppt/presentation.xml"].decode()
pres_rels = parts["ppt/_rels/presentation.xml.rels"].decode()


def override(name, ctype):
    global ct
    ct = ct.replace("</Types>", f'<Override PartName="/{name}" ContentType="{ctype}"/></Types>')


def default(ext, ctype):
    global ct
    if f'Extension="{ext}"' not in ct:
        ct = ct.replace("</Types>", f'<Default Extension="{ext}" ContentType="{ctype}"/></Types>')


def add_rel(rels, rid, rtype, target):
    return rels.replace("</Relationships>", f'<Relationship Id="{rid}" Type="{rtype}" Target="{target}"/></Relationships>')


def title(text, sid=2):
    return (f'<p:sp><p:nvSpPr><p:cNvPr id="{sid}" name="Label"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>'
            '<p:spPr><a:xfrm><a:off x="457200" y="228600"/><a:ext cx="11277600" cy="685800"/></a:xfrm>'
            '<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/>'
            f'<a:p><a:r><a:rPr lang="en-US" sz="2800"/><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>')


def pic(sid, rid, x, y, cx, cy, effects="", blip_ext=""):
    return (f'<p:pic><p:nvPicPr><p:cNvPr id="{sid}" name="Picture {sid}"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr>'
            f'<p:blipFill><a:blip r:embed="{rid}">{blip_ext}</a:blip><a:stretch><a:fillRect/></a:stretch></p:blipFill>'
            f'<p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm>'
            f'<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>{effects}</p:spPr></p:pic>')


def slide(body):
    return (HEAD + f'<p:sld {NS} mc:Ignorable="a14"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/>'
            '<p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>' + body +
            '</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>')


media = {
    "ppt/media/probe-shape.emf": (open(f"{ASSETS}/shape.emf", "rb").read(), "emf", "image/x-emf"),
    "ppt/media/probe-shape.wmf": (open(f"{ASSETS}/shape.wmf", "rb").read(), "wmf", "image/x-wmf"),
    "ppt/media/probe-eq.png": (open(f"{ASSETS}/eq.png", "rb").read(), "png", "image/png"),
}
for name, (data, ext, ctype) in media.items():
    parts[name] = data
    default(ext, ctype)

LAYOUT = f'<Relationship Id="rId1" Type="{R}/slideLayout" Target="../slideLayouts/slideLayout6.xml"/>'
CHART = "../media/image1.png"
PIC = (2286000, 1371600, 7315200, 3657600)

EQ_CHOICE = ('<p:sp><p:nvSpPr><p:cNvPr id="3" name="Equation"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>'
             '<p:spPr><a:xfrm><a:off x="2286000" y="2286000"/><a:ext cx="7315200" cy="1371600"/></a:xfrm>'
             '<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/>'
             '<a:p><a14:m><m:oMathPara xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"><m:oMath>'
             '<m:r><a:rPr lang="en-US" sz="4000" i="1"><a:latin typeface="Cambria Math"/></a:rPr><m:t>CHOICE y</m:t></m:r>'
             '<m:sSup><m:e><m:r><a:rPr lang="en-US" sz="4000" i="1"><a:latin typeface="Cambria Math"/></a:rPr><m:t>z</m:t></m:r></m:e>'
             '<m:sup><m:r><a:rPr lang="en-US" sz="4000" i="1"><a:latin typeface="Cambria Math"/></a:rPr><m:t>3</m:t></m:r></m:sup></m:sSup>'
             '</m:oMath></m:oMathPara></a14:m><a:endParaRPr lang="en-US"/></a:p></p:txBody></p:sp>')
EQ_FALLBACK = ('<p:sp><p:nvSpPr><p:cNvPr id="3" name="Equation"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>'
               '<p:spPr><a:xfrm><a:off x="2286000" y="2286000"/><a:ext cx="7315200" cy="1371600"/></a:xfrm>'
               '<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch></a:blipFill></p:spPr>'
               '<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t> </a:t></a:r></a:p></p:txBody></p:sp>')

new = [
    ("PROBE EMF picture (red disc VEC)", pic(3, "rId2", *PIC), [("rId2", IMAGE, "../media/probe-shape.emf")]),
    ("PROBE WMF picture (red disc VEC)", pic(3, "rId2", *PIC), [("rId2", IMAGE, "../media/probe-shape.wmf")]),
    ("PROBE equation with fallback picture",
     f'<mc:AlternateContent><mc:Choice Requires="a14">{EQ_CHOICE}</mc:Choice><mc:Fallback>{EQ_FALLBACK}</mc:Fallback></mc:AlternateContent>',
     [("rId2", IMAGE, "../media/probe-eq.png")]),
    ("PROBE equation without fallback",
     f'<mc:AlternateContent><mc:Choice Requires="a14">{EQ_CHOICE}</mc:Choice></mc:AlternateContent>', []),
    ("PROBE equation bare a14:m, no AlternateContent", EQ_CHOICE, []),
    ("PROBE soft edges",
     pic(3, "rId2", *PIC, effects='<a:effectLst><a:softEdge rad="508000"/></a:effectLst>'), [("rId2", IMAGE, CHART)]),
    ("PROBE glow red",
     pic(3, "rId2", *PIC, effects='<a:effectLst><a:glow rad="406400"><a:srgbClr val="FF0000"><a:alpha val="80000"/></a:srgbClr></a:glow></a:effectLst>'),
     [("rId2", IMAGE, CHART)]),
    ("PROBE reflection",
     pic(3, "rId2", 2286000, 914400, 7315200, 2743200,
         effects='<a:effectLst><a:reflection blurRad="6350" stA="80000" endA="300" endPos="90000" dist="0" dir="5400000" sy="-100000" algn="bl" rotWithShape="0"/></a:effectLst>'),
     [("rId2", IMAGE, CHART)]),
    ("PROBE outer shadow (control)",
     pic(3, "rId2", *PIC, effects='<a:effectLst><a:outerShdw blurRad="254000" dist="254000" dir="2700000" algn="tl" rotWithShape="0"><a:srgbClr val="0000FF"><a:alpha val="90000"/></a:srgbClr></a:outerShdw></a:effectLst>'),
     [("rId2", IMAGE, CHART)]),
    ("PROBE artistic effect pencil sketch",
     pic(3, "rId2", *PIC, blip_ext='<a:extLst><a:ext uri="{BEBA8EAE-BF5A-486C-A8C5-ECC9F3942E4B}"><a14:imgProps><a14:imgLayer r:embed="rId3"><a14:imgEffect><a14:artisticPencilSketch/></a14:imgEffect></a14:imgLayer></a14:imgProps></a:ext></a:extLst>'),
     [("rId2", IMAGE, CHART), ("rId3", "http://schemas.microsoft.com/office/2007/relationships/hdphoto", CHART)]),
    ("PROBE shape soft edges", '<p:sp><p:nvSpPr><p:cNvPr id="3" name="Rect"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="2286000" y="1371600"/><a:ext cx="7315200" cy="3657600"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="22AA22"/></a:solidFill><a:effectLst><a:softEdge rad=\"508000\"/></a:effectLst></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="4000"/><a:t>SHAPE</a:t></a:r></a:p></p:txBody></p:sp>', []),
    ("PROBE shape glow red", '<p:sp><p:nvSpPr><p:cNvPr id="3" name="Rect"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="2286000" y="1371600"/><a:ext cx="7315200" cy="3657600"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="22AA22"/></a:solidFill><a:effectLst><a:glow rad=\"406400\"><a:srgbClr val=\"FF0000\"><a:alpha val=\"80000\"/></a:srgbClr></a:glow></a:effectLst></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="4000"/><a:t>SHAPE</a:t></a:r></a:p></p:txBody></p:sp>', []),
]

next_sld = 300
next_rid = 100
for i, (label, body, rels) in enumerate(new, start=5):
    name = f"ppt/slides/slide{i}.xml"
    parts[name] = slide(title(label) + body).encode()
    r = HEAD + f'<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{LAYOUT}'
    r += "".join(f'<Relationship Id="{a}" Type="{b}" Target="{c}"/>' for a, b, c in rels) + "</Relationships>"
    parts[f"ppt/slides/_rels/slide{i}.xml.rels"] = r.encode()
    override(name, "application/vnd.openxmlformats-officedocument.presentationml.slide+xml")
    rid = f"rId{next_rid}"
    pres_rels = add_rel(pres_rels, rid, f"{R}/slide", f"slides/slide{i}.xml")
    pres = pres.replace("</p:sldIdLst>", f'<p:sldId id="{next_sld}" r:id="{rid}"/></p:sldIdLst>')
    next_sld += 1
    next_rid += 1

# Slide 1: a modern comment with a reply, and a second modern comment that is resolved.
AUTH = "{11111111-1111-4111-8111-111111111111}"
parts["ppt/authors.xml"] = (HEAD + f'<p188:authorLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" '
    f'xmlns:r="{R}" xmlns:p188="{P188}"><p188:author id="{AUTH}" name="Modern Author" initials="MA" '
    'userId="Modern Author" providerId="None"/></p188:authorLst>').encode()
override("ppt/authors.xml", "application/vnd.ms-powerpoint.authors+xml")
pres_rels = add_rel(pres_rels, "rId99", "http://schemas.microsoft.com/office/2018/10/relationships/authors", "authors.xml")
sld1_id = re.search(r'<p:sldId id="(\d+)" r:id="rId7"/>', pres).group(1)


def modern(cid, text, extra="", status=""):
    st = f' status="{status}"' if status else ""
    return (f'<p188:cm id="{cid}" authorId="{AUTH}" created="2026-12-01T10:00:00.000"{st}>'
            f'<pc:sldMkLst xmlns:pc="http://schemas.microsoft.com/office/powerpoint/2013/main/command"><pc:docMk/>'
            f'<pc:sldMk cId="0" sldId="{sld1_id}"/></pc:sldMkLst><p188:pos x="10668000" y="152400"/>{extra}'
            f'<p188:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>{text}</a:t></a:r></a:p></p188:txBody></p188:cm>')


reply = ('<p188:replyLst><p188:reply id="{33333333-3333-4333-8333-333333333333}" authorId="' + AUTH +
         '" created="2026-12-01T11:00:00.000"><p188:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/>'
         '<a:t>PROBE modern reply</a:t></a:r></a:p></p188:txBody></p188:reply></p188:replyLst>')
parts["ppt/comments/modernComment_probe.xml"] = (HEAD + f'<p188:cmLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" '
    f'xmlns:r="{R}" xmlns:p188="{P188}">'
    + modern("{22222222-2222-4222-8222-222222222222}", "PROBE modern comment", reply)
    + modern("{44444444-4444-4444-8444-444444444444}", "PROBE modern resolved comment", status="resolved")
    + "</p188:cmLst>").encode()
override("ppt/comments/modernComment_probe.xml", "application/vnd.ms-powerpoint.comments+xml")
s1r = parts["ppt/slides/_rels/slide1.xml.rels"].decode()
s1r = add_rel(s1r, "rId90", "http://schemas.microsoft.com/office/2018/10/relationships/comments", "../comments/modernComment_probe.xml")
parts["ppt/slides/_rels/slide1.xml.rels"] = s1r.encode()
s1 = parts["ppt/slides/slide1.xml"].decode()
ext = ('<p:extLst><p:ext uri="{6950BFC3-D8DA-4A85-94F7-54DA5524770B}">'
       f'<p188:commentRel xmlns:p188="{P188}" r:id="rId90"/></p:ext></p:extLst>')
assert "<p:extLst>" not in s1
s1 = s1.replace("</p:clrMapOvr>", "</p:clrMapOvr>" + ext, 1) if "</p:clrMapOvr>" in s1 else s1.replace("</p:sld>", ext + "</p:sld>")
parts["ppt/slides/slide1.xml"] = s1.encode()

# Slide 2: classic comments, two authors, a reply through p15:threadingInfo, one at the right edge.
parts["ppt/commentAuthors.xml"] = (HEAD + '<p:cmAuthorLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" '
    f'xmlns:r="{R}" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">'
    '<p:cmAuthor id="1" name="Classic Author" initials="CA" lastIdx="2" clrIdx="0"/>'
    '<p:cmAuthor id="2" name="Second Classic" initials="SC" lastIdx="1" clrIdx="1"/></p:cmAuthorLst>').encode()
override("ppt/commentAuthors.xml", "application/vnd.openxmlformats-officedocument.presentationml.commentAuthors+xml")
pres_rels = add_rel(pres_rels, "rId98", f"{R}/commentAuthors", "commentAuthors.xml")
P15 = "http://schemas.microsoft.com/office/powerpoint/2012/main"
TI = "{C676402C-5697-4E1C-873F-D02D1690AC5C}"
parts["ppt/comments/comment1.xml"] = (HEAD + '<p:cmLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" '
    f'xmlns:r="{R}" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">'
    f'<p:cm authorId="1" dt="2026-12-01T09:00:00.000" idx="1"><p:pos x="100" y="100"/><p:text>PROBE classic comment</p:text>'
    f'<p:extLst><p:ext uri="{TI}"><p15:threadingInfo xmlns:p15="{P15}" timeZoneBias="0"/></p:ext></p:extLst></p:cm>'
    f'<p:cm authorId="2" dt="2026-12-01T09:30:00.000" idx="1"><p:pos x="100" y="100"/><p:text>PROBE classic reply</p:text>'
    f'<p:extLst><p:ext uri="{TI}"><p15:threadingInfo xmlns:p15="{P15}" timeZoneBias="0"><p15:parentCm authorId="1" idx="1"/></p15:threadingInfo></p:ext></p:extLst></p:cm>'
    f'<p:cm authorId="1" dt="2026-12-01T10:00:00.000" idx="2"><p:pos x="5000" y="3000"/><p:text>PROBE classic plain, no extLst</p:text></p:cm>'
    '</p:cmLst>').encode()
override("ppt/comments/comment1.xml", "application/vnd.openxmlformats-officedocument.presentationml.comments+xml")
s2r = parts["ppt/slides/_rels/slide2.xml.rels"].decode()
parts["ppt/slides/_rels/slide2.xml.rels"] = add_rel(s2r, "rId91", f"{R}/comments", "../comments/comment1.xml").encode()

parts["[Content_Types].xml"] = ct.encode()
parts["ppt/presentation.xml"] = pres.encode()
parts["ppt/_rels/presentation.xml.rels"] = pres_rels.encode()
with zipfile.ZipFile(OUT, "w", zipfile.ZIP_DEFLATED) as out:
    out.writestr("[Content_Types].xml", parts.pop("[Content_Types].xml"))
    for n, d in parts.items():
        out.writestr(n, d)
print("wrote", OUT)
