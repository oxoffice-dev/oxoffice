# System fallback test fonts

Two subsets of Noto Sans CJK SC that stand in for the host's system fonts in
`tests/system_fallback.rs`, so the system-font fallback is tested the same way on
every machine. They are test data only and never bundled.

- `OxofficeFallbackTest.otf`, family `Oxoffice Fallback Test`: `猫犬山川`.
- `OxofficeNamedTest.otf`, family `Oxoffice Named Test`: `猫犬山川你好こABCabc`.

None of `猫犬山川` is in the bundled fonts; `你好` is (Noto Sans SC subset) and `こ` too (Noto Sans JP subset). Licence: SIL Open Font
License 1.1, see `LICENSE-NotoSansCJK`; the family names avoid the reserved
name "Source".

Source: the `Noto Sans CJK SC` face of `NotoSansCJK-Regular.ttc` from Debian's
`fonts-noto-cjk` 1:20240730 (SHA-256
`b76b0433203017ca80401b2ee0dd69350349871c4b19d504c34dbdd80541690a`).
Reproduce with FontTools:

```python
from fontTools import subset
from fontTools.ttLib import TTCollection, TTFont

face = next(f for f in TTCollection("NotoSansCJK-Regular.ttc").fonts
            if f["name"].getDebugName(1) == "Noto Sans CJK SC")
face.save("sc.otf")

def make(out, family, text):
    font = TTFont("sc.otf")
    options = subset.Options()
    options.name_IDs = ["*"]
    options.name_languages = ["*"]
    options.notdef_outline = True
    options.layout_features = []
    options.hinting = False
    options.desubroutinize = True
    subsetter = subset.Subsetter(options)
    subsetter.populate(text=text)
    subsetter.subset(font)
    postscript = family.replace(" ", "")
    for record in font["name"].names:
        if record.nameID in (1, 4, 16, 21):
            record.string = family
        elif record.nameID in (6, 20):
            record.string = postscript
        elif record.nameID == 3:
            record.string = postscript + "-fixture"
        elif record.nameID in (2, 17, 22):
            record.string = "Regular"
    cff = font["CFF "].cff
    cff.fontNames = [postscript]
    top = cff.topDictIndex[0]
    for key in ("FullName", "FamilyName"):
        if hasattr(top, key):
            setattr(top, key, family)
    font.save(out)

make("OxofficeFallbackTest.otf", "Oxoffice Fallback Test", "猫犬山川")
make("OxofficeNamedTest.otf", "Oxoffice Named Test", "猫犬山川你好こABCabc")
```

## Colour bitmap emoji test font

`OxofficeColourEmojiTest.ttf`, family `Oxoffice Colour Emoji Test`: a
colour bitmap face (`CBDT`/`CBLC` tables, no outlines) like Noto Color Emoji,
holding one picture that its cmap maps for `\U0001F4DD` (the memo emoji) and
for `猫`. It stands in for the colour emoji face a host may have, which a
renderer cannot fill and a PDF cannot embed, so the fallback must pass it by:
`猫` is drawn by `OxofficeFallbackTest.otf` and never by this face, and
`\U0001F4DD` is drawn as a missing glyph. Test data only, never bundled.
Licence: SIL Open Font License 1.1 (`LICENSE-NotoColorEmoji`).

Source: `NotoColorEmoji.ttf` 2.051 (`noto-emoji:20250818`, Debian's
`fonts-noto-color-emoji`). Reproduce with FontTools:

```python
from fontTools import subset
from fontTools.ttLib import TTFont

font = TTFont("NotoColorEmoji.ttf")
options = subset.Options()
options.name_IDs = ["*"]
options.name_languages = ["*"]
options.notdef_outline = True
options.layout_features = []
options.drop_tables += ["GSUB"]
options.hinting = False
subsetter = subset.Subsetter(options)
subsetter.populate(unicodes=[0x1F4DD])
subsetter.subset(font)

glyph = font.getBestCmap()[0x1F4DD]
for table in font["cmap"].tables:
    if table.isUnicode():
        table.cmap[0x732B] = glyph

family = "Oxoffice Colour Emoji Test"
postscript = family.replace(" ", "")
for record in font["name"].names:
    if record.nameID in (1, 4, 16):
        record.string = family
    elif record.nameID == 6:
        record.string = postscript
    elif record.nameID == 3:
        record.string = postscript + ";oxoffice-test"
    elif record.nameID == 5:
        record.string = "Version 1.0 (test subset)"
font.save("OxofficeColourEmojiTest.ttf")
```

## Outline face with a bitmap strike test font

`OxofficeStrikeTest.otf`, family `Oxoffice Strike Test`: CFF outlines and an
(empty) `sbix` table, as a colour text face carries. `猫` has its outline;
`犬` has an empty glyph, standing for an emoji whose picture is in the strike
only. The fallback must take `猫` from it and `犬` from a face that draws it as
an outline. Derived from `OxofficeFallbackTest.otf` (SIL Open Font License 1.1,
`LICENSE-NotoSansCJK`); test data only, never bundled.

```python
from fontTools import subset
from fontTools.ttLib import TTFont, newTable

family = "Oxoffice Strike Test"
font = TTFont("OxofficeFallbackTest.otf")
options = subset.Options()
options.name_IDs = ["*"]
options.name_languages = ["*"]
options.notdef_outline = True
options.layout_features = []
options.hinting = False
options.desubroutinize = True
subsetter = subset.Subsetter(options)
subsetter.populate(text="猫犬")
subsetter.subset(font)

cff = font["CFF "].cff
top = cff.topDictIndex[0]
top.CharStrings[font.getBestCmap()[ord("犬")]].program = ["endchar"]

sbix = newTable("sbix")
sbix.version = 1
sbix.flags = 1
sbix.strikes = {}
font["sbix"] = sbix

postscript = family.replace(" ", "")
for record in font["name"].names:
    if record.nameID in (1, 4, 16, 21):
        record.string = family
    elif record.nameID in (6, 20):
        record.string = postscript
    elif record.nameID == 3:
        record.string = postscript + "-fixture"
    elif record.nameID in (2, 17, 22):
        record.string = "Regular"
cff.fontNames = [postscript]
for key in ("FullName", "FamilyName"):
    if hasattr(top, key):
        setattr(top, key, family)
font.save("OxofficeStrikeTest.otf")
```
