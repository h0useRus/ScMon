"""Makes the overlay's font, crates/scmon/assets/fonts/ScMonHud.ttf, from Chakra Petch.

Chakra Petch (SIL Open Font License) is built like the lettering of the game's own notices, but its
corners are cut straight. This rounds them, sets the weight between SemiBold and Bold, makes the
letters a little narrower, puts a foot under the 1 and keeps the Latin part only.

    pip install fonttools
    python tools/font/make.py
"""

import io
import math
import pathlib
import urllib.request

from fontTools import subset
from fontTools.pens.cu2quPen import Cu2QuPen
from fontTools.pens.recordingPen import DecomposingRecordingPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib import TTFont

SOURCE = "https://raw.githubusercontent.com/google/fonts/main/ofl/chakrapetch/ChakraPetch-{}.ttf"
OUT = pathlib.Path(__file__).parents[2] / "crates/scmon/assets/fonts/ScMonHud.ttf"
NAME = "ScMon HUD"
# How far from SemiBold to Bold, and the letters' width.
BOLDER, WIDTH = 0.8, 0.93
# How far a rounded corner reaches past the cut, as a part of the cut's side; the small rounding of
# the other corners; the longest edge that is a cut corner (font units, 1000 to the em).
REACH, SOFT, LONGEST = 0.65, 12, 240


def load(weight):
    font = TTFont(io.BytesIO(urllib.request.urlopen(SOURCE.format(weight)).read()))
    options = subset.Options(layout_features=["kern", "mark", "ccmp"], glyph_names=True)
    options.name_IDs = ["*"]
    options.notdef_outline = True
    only = subset.Subsetter(options)
    only.populate(unicodes=[*range(0x20, 0x250), *range(0x2000, 0x2070), 0x20AC, 0x2122, 0x2212])
    only.subset(font)
    return font


def between(a, b, k):
    return round(a + (b - a) * k)


def embolden(font, bold):
    for name in font.getGlyphOrder():
        g, h = font["glyf"][name], bold["glyf"][name]
        if g.isComposite():
            for c, d in zip(g.components, h.components):
                c.x, c.y = between(c.x, d.x, BOLDER), between(c.y, d.y, BOLDER)
        elif g.numberOfContours > 0:
            # A few glyphs are drawn differently in Bold: they stay as they are.
            if len(g.coordinates) != len(h.coordinates):
                continue
            for i, (p, q) in enumerate(zip(list(g.coordinates), list(h.coordinates))):
                g.coordinates[i] = (between(p[0], q[0], BOLDER), between(p[1], q[1], BOLDER))
        width, left = font["hmtx"][name]
        font["hmtx"][name] = (between(width, bold["hmtx"][name][0], BOLDER), left)


def minus(a, b):
    return (a[0] - b[0], a[1] - b[1])


def turn(u, v):
    return math.degrees(math.atan2(u[0] * v[1] - u[1] * v[0], u[0] * v[0] + u[1] * v[1]))


def meet(p, u, q, v):
    w = minus(q, p)
    t = (w[0] * v[1] - w[1] * v[0]) / (u[0] * v[1] - u[1] * v[0])
    return (p[0] + u[0] * t, p[1] + u[1] * t)


def move(p, edge, distance, limit):
    k = min(distance / math.hypot(*edge), limit)
    return (p[0] + edge[0] * k, p[1] + edge[1] * k)


def rounded(points):
    """The closed polygon as lines and curves, its cut corners round."""
    points = [p for i, p in enumerate(points) if p != points[i - 1]]
    n = len(points)
    edges = [minus(points[(i + 1) % n], points[i]) for i in range(n)]
    cuts = set()
    for i, (dx, dy) in enumerate(edges):
        a, b = turn(edges[i - 1], edges[i]), turn(edges[i], edges[(i + 1) % n])
        diagonal = 0.3 < abs(dx) / (abs(dy) + 0.01) < 3.3
        if diagonal and a * b > 0 and 20 < abs(a) < 70 and 20 < abs(b) < 70:
            if abs(a + b) < 130 and math.hypot(dx, dy) < LONGEST and (i - 1) % n not in cuts:
                cuts.add(i)
    out = []
    for i in range(n):
        if (i - 1) % n in cuts:
            continue
        p, before, after = points[i], edges[i - 1], edges[i]
        back = (-before[0], -before[1])
        if i in cuts:
            q, after = points[(i + 1) % n], edges[(i + 1) % n]
            corner = meet(p, before, q, after)
            s = move(p, back, REACH * math.dist(corner, p), 0.45)
            t = move(q, after, REACH * math.dist(corner, q), 0.45)
            out += [
                ("lineTo", [s]),
                ("curveTo", [move(e, minus(corner, e), 1e9, 0.5523) for e in (s, t)] + [t]),
            ]
        elif abs(turn(before, after)) > 25:
            s, t = move(p, back, SOFT, 0.4), move(p, after, SOFT, 0.4)
            out += [("lineTo", [s]), ("qCurveTo", [p, t])]
        else:
            out.append(("lineTo", [p]))
    return out


def round_corners(font):
    glyphs, made = font.getGlyphSet(), {}
    for name in font.getGlyphOrder():
        record = DecomposingRecordingPen(glyphs)
        glyphs[name].draw(record)
        glyph = TTGlyphPen(None)
        pen = Cu2QuPen(glyph, 1, all_quadratic=True)
        points = []
        for op, args in record.value:
            if op in ("moveTo", "lineTo"):
                points = [args[0]] if op == "moveTo" else [*points, args[0]]
            elif op == "closePath":
                first, *rest = rounded(points)
                pen.moveTo(first[1][-1])
                for step, to in rest:
                    getattr(pen, step)(*to)
                pen.closePath()
            else:
                raise ValueError(f"{name}: {op}, only straight outlines are expected")
        if name == "one":
            foot(glyph, points)
        made[name] = glyph.glyph()
    for name, glyph in made.items():
        font["glyf"][name] = glyph


def foot(pen, points):
    """The bar the game's 1 stands on, as wide as the flag and the same to the right."""
    stem = [x for x, y in points if y == 0]
    left, right = min(x for x, _ in points), max(stem)
    reach = min(stem) - left
    bar = [(left, 0), (left, 94), (right + reach, 94), (right + reach, 0)]
    pen.moveTo(bar[0])
    for p in bar[1:]:
        pen.lineTo(p)
    pen.closePath()


def narrow(font):
    for name in font.getGlyphOrder():
        glyph, width = font["glyf"][name], font["hmtx"][name][0]
        if glyph.numberOfContours > 0:
            glyph.recalcBounds(font["glyf"])
            if name == "one":
                width = glyph.xMax + glyph.xMin
            glyph.coordinates.scale((WIDTH, 1))
            glyph.coordinates.toInt()
        glyph.recalcBounds(font["glyf"])
        font["hmtx"][name] = (round(width * WIDTH), getattr(glyph, "xMin", 0) or 0)
    for lookup in font["GPOS"].table.LookupList.Lookup if "GPOS" in font else []:
        for table in lookup.SubTable:
            table = getattr(table, "ExtSubTable", table)
            if table.LookupType != 2:
                continue
            unpair(table, "one")
            pairs = [r for s in getattr(table, "PairSet", None) or [] for r in s.PairValueRecord]
            for c in getattr(table, "Class1Record", None) or []:
                pairs += c.Class2Record
            for r in pairs:
                if r.Value1 is not None and hasattr(r.Value1, "XAdvance"):
                    r.Value1.XAdvance = round(r.Value1.XAdvance * WIDTH)


def unpair(table, name):
    """No kerning for a glyph: its shape is no longer the one the pairs were made for."""
    for s in getattr(table, "PairSet", None) or []:
        s.PairValueRecord = [r for r in s.PairValueRecord if r.SecondGlyph != name]
        s.PairValueCount = len(s.PairValueRecord)
    glyphs = table.Coverage.glyphs
    if name in glyphs:
        if table.Format == 1:
            del table.PairSet[glyphs.index(name)]
            table.PairSetCount = len(table.PairSet)
        glyphs.remove(name)
    if table.Format == 2:
        table.ClassDef1.classDefs.pop(name, None)
        table.ClassDef2.classDefs.pop(name, None)


def rename(font):
    names = font["name"]
    note = f"{NAME}: made from Chakra Petch for ScMon (corners rounded, narrower, Latin only)."
    texts = {1: NAME, 2: "Regular", 3: f"{NAME} 1", 4: NAME, 6: "ScMonHUD-Regular", 10: note}
    for i in (16, 17, 21, 22):
        names.removeNames(nameID=i)
    for i, text in texts.items():
        names.removeNames(nameID=i)
        names.setName(text, i, 3, 1, 0x409)


font = load("SemiBold")
embolden(font, load("Bold"))
round_corners(font)
narrow(font)
rename(font)
# The hints fit the old outlines.
for table in ("fpgm", "prep", "cvt ", "gasp", "DSIG"):
    if table in font:
        del font[table]
font.save(OUT)
print(OUT, OUT.stat().st_size, "bytes,", len(font.getGlyphOrder()), "glyphs")
