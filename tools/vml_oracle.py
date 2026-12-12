"""Builds `vml_oracle.docx`, a Word file of shapes whose drawing the render reads
from LibreOffice's reading of Word, not from a Word print. Open it in Word (Mac or
Windows), export to PDF, and compare with `oxoffice docx convert vml_oracle.docx`.

What to check, one shape per paragraph, top to bottom:
 1-4  a linear gradient fill, `angle` 0, 90, 180, -45 with color red and color2 blue:
      which colour is at the top (we draw blue at the top for angle 0, red at the right for 90)
 5    a radial gradient (`gradientRadial`, focusposition .5,.5): which colour is in the centre
      (we draw color2 = red in the centre, color = yellow at the edge)
 6    dashes: shortdash, dot, dash, longdashdot of a 3 pt stroke: the dash and gap lengths
 7    a text box (v:textbox inset 10pt,20pt,5pt,5pt): where the text starts in the box
 8    a freeform triangle from a shapetype path
 9-12 DrawingML preset shapes `can`, `cube`, `bevel`, `foldedCorner` filled FFCC00: how much
      lighter or darker their shaded faces are than the plain fill (we blend towards white by
      0.4 for the can's lid and 0.2 for the cube's top, towards black by 0.2 for the cube's side:
      LibreOffice's factors; measure the faces' colours in the Word PDF)

Usage: python3 tools/vml_oracle.py [out.docx]   (standard library only)
"""
import sys
import zipfile

NS = (
    'xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" '
    'xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" '
    'xmlns:w10="urn:schemas-microsoft-com:office:word" '
    'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" '
    'xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" '
    'xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" '
    'xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"'
)


def pict(inner):
    return f"<w:p><w:r><w:pict>{inner}</w:pict></w:r><w:r><w:t> </w:t></w:r></w:p>"


def gradient(angle):
    return pict(
        f'<v:rect style="width:120pt;height:50pt" fillcolor="#FF0000" stroked="f">'
        f'<v:fill type="gradient" color2="#0000FF" angle="{angle}"/></v:rect>'
    )


body = "".join(gradient(angle) for angle in (0, 90, 180, -45))
body += pict(
    '<v:oval style="width:80pt;height:80pt" fillcolor="#FFFF00" stroked="f">'
    '<v:fill type="gradientRadial" color2="#FF0000" focusposition=".5,.5"/></v:oval>'
)
for dash in ("shortdash", "dot", "dash", "longdashdot"):
    body += pict(
        f'<v:rect style="width:200pt;height:20pt" filled="f" strokecolor="#000000" strokeweight="3pt">'
        f'<v:stroke dashstyle="{dash}"/></v:rect>'
    )
body += pict(
    '<v:shapetype id="_x0000_t202" coordsize="21600,21600" o:spt="202" path="m,l,21600r21600,l21600,xe"/>'
    '<v:shape type="#_x0000_t202" style="width:200pt;height:70pt" fillcolor="#E0E0FF" strokecolor="#333333">'
    '<v:textbox inset="10pt,20pt,5pt,5pt"><w:txbxContent><w:p><w:r><w:t>Text in a VML box</w:t></w:r></w:p>'
    "</w:txbxContent></v:textbox></v:shape>"
)
body += pict(
    '<v:shapetype id="_x0000_t5" coordsize="21600,21600" o:spt="5" path="m10800,l,21600r21600,xe"/>'
    '<v:shape type="#_x0000_t5" style="width:80pt;height:60pt" fillcolor="#C00000" strokecolor="#0000FF"/>'
)



def preset(name):
    return (
        '<w:p><w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0">'
        '<wp:extent cx="1524000" cy="1016000"/><wp:docPr id="1" name="preset"/>'
        '<a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">'
        "<wps:wsp><wps:cNvSpPr/><wps:spPr>"
        '<a:xfrm><a:off x="0" y="0"/><a:ext cx="1524000" cy="1016000"/></a:xfrm>'
        f'<a:prstGeom prst="{name}"><a:avLst/></a:prstGeom>'
        '<a:solidFill><a:srgbClr val="FFCC00"/></a:solidFill>'
        '<a:ln w="12700"><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a:ln>'
        "</wps:spPr><wps:bodyPr/></wps:wsp></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"
    )


for name in ("can", "cube", "bevel", "foldedCorner"):
    body += preset(name)

document = (
    f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document {NS}><w:body>{body}'
    '<w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" '
    'w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/></w:sectPr></w:body></w:document>'
)
content_types = (
    '<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
    '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
    '<Default Extension="xml" ContentType="application/xml"/>'
    '<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>'
)
rels = (
    '<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
    '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>'
)
out = sys.argv[1] if len(sys.argv) > 1 else "vml_oracle.docx"
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
    z.writestr("[Content_Types].xml", content_types)
    z.writestr("_rels/.rels", rels)
    z.writestr("word/document.xml", document)
print(out)
