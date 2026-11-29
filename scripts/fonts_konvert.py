"""Konvert: konwersja czcionek TTF / OTF / WOFF / WOFF2 (fontTools).

Użycie:  fonts-konvert convert WEJŚCIE WYJŚCIE
Format wyjścia wynika z rozszerzenia. Kształty liter są przeliczane, gdy trzeba:
OTF (krzywe sześcienne CFF) -> TTF (kwadratowe glyf) i odwrotnie.
Kod wyjścia: 0 = sukces, 1 = błąd konwersji, 2 = złe wywołanie.
"""

import os
import sys

from fontTools.pens.cu2quPen import Cu2QuPen
from fontTools.pens.t2CharStringPen import T2CharStringPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.fontBuilder import FontBuilder
from fontTools.ttLib import TTFont, newTable

# Tabele związane tylko z konturami TrueType (hinting)
TT_ONLY = ("glyf", "loca", "fpgm", "prep", "cvt ", "gasp", "hdmx", "LTSH", "VDMX", "cvar", "gvar")


def otf_to_ttf(font: TTFont) -> None:
    """CFF -> glyf (jak fontTools/Snippets/otf2ttf.py)."""
    order = font.getGlyphOrder()
    gs = font.getGlyphSet()
    glyphs = {}
    for name in order:
        tt = TTGlyphPen(gs)
        gs[name].draw(Cu2QuPen(tt, 1.0, reverse_direction=True))
        glyphs[name] = tt.glyph()
    font["loca"] = newTable("loca")
    font["glyf"] = glyf = newTable("glyf")
    glyf.glyphOrder = order
    glyf.glyphs = glyphs
    for t in ("CFF ", "CFF2", "VORG"):
        if t in font:
            del font[t]
    glyf.compile(font)
    hmtx = font["hmtx"]
    for name, g in glyf.glyphs.items():
        if hasattr(g, "xMin"):
            hmtx[name] = (hmtx[name][0], g.xMin)
    maxp = font["maxp"] = newTable("maxp")
    maxp.tableVersion = 0x00010000
    for attr in ("maxZones",):
        setattr(maxp, attr, 1)
    for attr in ("maxTwilightPoints", "maxStorage", "maxFunctionDefs", "maxInstructionDefs",
                 "maxStackElements", "maxSizeOfInstructions"):
        setattr(maxp, attr, 0)
    maxp.maxComponentElements = max(
        (len(getattr(g, "components", []) or []) for g in glyf.glyphs.values()), default=0)
    maxp.compile(font)
    post = font["post"]
    post.formatType = 2.0
    post.extraNames = []
    post.mapping = {}
    post.glyphOrder = order
    try:
        post.compile(font)
    except OverflowError:
        post.formatType = 3.0
    font.sfntVersion = "\x00\x01\x00\x00"


def ttf_to_otf(font: TTFont) -> None:
    """glyf -> CFF; krzywe kwadratowe zamieniane dokładnie na sześcienne."""
    order = font.getGlyphOrder()
    gs = font.getGlyphSet()
    hmtx = font["hmtx"]
    charstrings = {}
    for name in order:
        pen = T2CharStringPen(hmtx[name][0], gs)
        gs[name].draw(pen)
        charstrings[name] = pen.getCharString()
    names = font["name"]
    ps = names.getDebugName(6) or (names.getDebugName(1) or "Font").replace(" ", "")
    info = {
        "FullName": names.getDebugName(4) or ps,
        "FamilyName": names.getDebugName(1) or ps,
        "Weight": names.getDebugName(2) or "Regular",
    }
    for t in TT_ONLY:
        if t in font:
            del font[t]
    fb = FontBuilder(font=font, isTTF=False)
    fb.setupCFF(ps, info, charstrings, {})
    maxp = font["maxp"] = newTable("maxp")
    maxp.tableVersion = 0x00005000
    maxp.numGlyphs = len(order)
    post = font["post"]
    post.formatType = 3.0
    font.sfntVersion = "OTTO"
    # metryki pionowe/poziome przeliczone z nowych konturów
    font.recalcBBoxes = True


def convert(src: str, dst: str) -> None:
    ext = os.path.splitext(dst)[1].lower().lstrip(".")
    if ext not in ("ttf", "otf", "woff", "woff2"):
        raise ValueError(f"nieobsługiwany format wyjściowy: {ext}")
    font = TTFont(src, recalcBBoxes=True, recalcTimestamp=False)
    cff = "CFF " in font or "CFF2" in font
    if ext == "ttf" and cff:
        if "CFF2" in font:
            raise ValueError("czcionki zmienne CFF2 nie są obsługiwane przy zamianie na TTF")
        otf_to_ttf(font)
    elif ext == "otf" and not cff:
        if "gvar" in font or "fvar" in font:
            raise ValueError("czcionki zmienne nie są obsługiwane przy zamianie na OTF")
        ttf_to_otf(font)
    font.flavor = ext if ext in ("woff", "woff2") else None
    tmp = dst + ".tmp"
    font.save(tmp)
    os.replace(tmp, dst)


def main(argv: list) -> int:
    if len(argv) != 4 or argv[1] != "convert":
        print(__doc__.strip(), file=sys.stderr)
        return 2
    try:
        convert(argv[2], argv[3])
    except Exception as e:  # noqa: BLE001
        print(f"błąd: {e}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
