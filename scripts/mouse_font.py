"""Mouse emblems for hints: SVG drawings -> a small font with one glyph per mouse action.

The emblems sit inside lines of text, so they are glyphs: egui lays them out, wraps and measures them like
letters and they share the baseline of the text around them. Each action has two glyphs, and a chip has two empty ends:
- the whole emblem (outline, dividers, the pressed button filled), at U+E000 + n, drawn in the text colour;
- the pressed part alone, at U+E010 + n, with zero advance and drawn back over the emblem before it, so a
  hint can paint it in the accent colour (`src/ui/mouse.rs`). Plain text shows the first glyph only.

SVG convention (`assets/mouse/mouse_<action>.svg`): viewBox "0 0 W 1000", y down, baseline at y = 800, cap
height at y = 111; filled paths only. Subpaths of one <path> combine even-odd (a ring is outer + hole);
separate <path>s add up. The pressed part is the <path id="press">.

usage:
  python mouse_font.py draw <dir> [suffix]      write the drawn set as SVGs
  python mouse_font.py build <dir> <out.ttf> [suffix]
"""
import math
import os
import re
import sys
import xml.etree.ElementTree as ET

ACTIONS = ["left", "right", "middle", "wheel", "double", "drag", "rdrag"]
BASE = 0xE000
PRESS = 0xE010
# the two ends of a chip: empty glyphs that only take room, the chip itself is painted behind the text
CHIP_L, CHIP_R = 0xE020, 0xE021
CHIP_PAD = 230
GAP = 330
# Fira Sans metrics, so the fallback font does not change the line height
UPM, ASC, DESC = 1000, 935, -265
BASELINE = 800
SIDE = 60


# ------------------------------------------------------------------------------------------ drawing

def rrect(x0, y0, x1, y1, rt, rb, n=10):
    """Rounded rectangle, top corners rt, bottom corners rb; clockwise on screen (y down)."""
    pts = []

    def arc(cx, cy, r, a0, a1):
        for i in range(n + 1):
            a = math.radians(a0 + (a1 - a0) * i / n)
            pts.append((cx + r * math.cos(a), cy + r * math.sin(a)))

    arc(x0 + rt, y0 + rt, rt, 180, 270)
    arc(x1 - rt, y0 + rt, rt, 270, 360)
    arc(x1 - rb, y1 - rb, rb, 0, 90)
    arc(x0 + rb, y1 - rb, rb, 90, 180)
    return pts


def clip(poly, keep):
    """Sutherland-Hodgman against one half-plane: keep(p) -> signed distance, >= 0 kept."""
    out = []
    for i, cur in enumerate(poly):
        prev = poly[i - 1]
        dc, dp = keep(cur), keep(prev)
        if dc >= 0:
            if dp < 0:
                t = dp / (dp - dc)
                out.append((prev[0] + (cur[0] - prev[0]) * t, prev[1] + (cur[1] - prev[1]) * t))
            out.append(cur)
        elif dp >= 0:
            t = dp / (dp - dc)
            out.append((prev[0] + (cur[0] - prev[0]) * t, prev[1] + (cur[1] - prev[1]) * t))
    return out


def rect(x0, y0, x1, y1):
    return [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]


def thick(points, w, n=8):
    """A polyline drawn with width w and round joins, as separate filled pieces."""
    parts = []
    for (ax, ay), (bx, by) in zip(points, points[1:]):
        dx, dy = bx - ax, by - ay
        ln = math.hypot(dx, dy)
        nx, ny = -dy / ln * w / 2, dx / ln * w / 2
        parts.append([(ax + nx, ay + ny), (bx + nx, by + ny), (bx - nx, by - ny), (ax - nx, ay - ny)])
    for (x, y) in points:
        parts.append([(x + w / 2 * math.cos(2 * math.pi * i / (4 * n)), y + w / 2 * math.sin(2 * math.pi * i / (4 * n))) for i in range(4 * n)])
    return parts


def arc_line(cx, cy, r, a0, a1, w, n=12):
    pts = [(cx + r * math.cos(math.radians(a0 + (a1 - a0) * i / n)), cy + r * math.sin(math.radians(a0 + (a1 - a0) * i / n))) for i in range(n + 1)]
    return thick(pts, w)


def d_of(polys):
    return " ".join("M" + " L".join(f"{x:.1f} {y:.1f}" for x, y in p) + " Z" for p in polys)


def draw_one(action):
    """One emblem: [(path d, is_press)], width."""
    # at 12-15 px one unit is 0.012-0.015 px: lines under ~85 units and gaps under ~90 units blur away
    # as tall as the line allows (ascent 935 over the baseline at 800, descent 265 under it)
    W0, top, bot, t = 780, -60, 1040, 100
    rt, rb = 380, 340
    ys = 470
    mid = W0 / 2
    line = 85
    paths = []
    outer = rrect(0, top, W0, bot, rt, rb)
    inner = rrect(t, top + t, W0 - t, bot - t, rt - t, rb - t)
    paths.append((d_of([outer, inner[::-1]]), False))
    paths.append((d_of([rect(t / 2, ys - line / 2, W0 - t / 2, ys + line / 2)]), False))
    if action in ("middle", "wheel"):
        # the wheel sits in the divider, filled
        wy0, wy1 = 90, 390
        paths.append((d_of([rect(mid - line / 2, top + t / 2, mid + line / 2, wy0 - 70)]), False))
        paths.append((d_of([rect(mid - line / 2, wy1 + 70, mid + line / 2, ys)]), False))
        paths.append((d_of([rrect(mid - 80, wy0, mid + 80, wy1, 80, 80)]), True))
    else:
        paths.append((d_of([rect(mid - line / 2, top + t / 2, mid + line / 2, ys)]), False))
        # the pressed button is the whole quarter of the body, ring included: a solid block reads at 12 px
        if action in ("left", "double", "drag"):
            press = clip(outer, lambda p: (mid - line / 2) - p[0])
        else:
            press = clip(outer, lambda p: p[0] - (mid + line / 2))
        press = clip(press, lambda p: (ys - line / 2) - p[1])
        paths.append((d_of([press]), True))
    w = W0
    mark = 100
    x = W0 + 100
    # the chip's label names the wheel and the double press («колесо», «2×ЛКМ»); a drag keeps its arrow
    if action in ("drag", "rdrag"):
        ay = 640
        for p in thick([(x, ay), (x + 340, ay)], mark) + thick([(x + 190, ay - 150), (x + 340, ay), (x + 190, ay + 150)], mark):
            paths.append((d_of([p]), False))
        w = x + 340 + mark / 2
    return paths, math.ceil(w)


def draw(dirname, suffix=""):
    os.makedirs(dirname, exist_ok=True)
    for a in ACTIONS:
        paths, w = draw_one(a)
        body = "\n".join(f'  <path{" id=\"press\"" if pr else ""} fill="{"#FF0000" if pr else "#FFFFFF"}" d="{d}"/>' for d, pr in paths)
        with open(os.path.join(dirname, f"mouse_{a}{suffix}.svg"), "w", encoding="utf-8") as f:
            f.write(f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} 1000">\n{body}\n</svg>\n')


# ------------------------------------------------------------------------------------------ building

def flatten(rec, steps=10):
    """RecordingPen value -> list of closed polygons."""
    polys, cur, pos = [], [], (0.0, 0.0)
    for op, args in rec:
        if op == "moveTo":
            if len(cur) > 2:
                polys.append(cur)
            cur, pos = [args[0]], args[0]
        elif op == "lineTo":
            cur.append(args[0])
            pos = args[0]
        elif op == "curveTo":
            (c1, c2, e) = args
            for i in range(1, steps + 1):
                t = i / steps
                u = 1 - t
                cur.append((u**3 * pos[0] + 3 * u * u * t * c1[0] + 3 * u * t * t * c2[0] + t**3 * e[0], u**3 * pos[1] + 3 * u * u * t * c1[1] + 3 * u * t * t * c2[1] + t**3 * e[1]))
            pos = e
        elif op == "qCurveTo":
            pts = list(args)
            # implied on-curve points between consecutive off-curve ones
            offs, end = pts[:-1], pts[-1]
            segs = []
            for i, c in enumerate(offs):
                e = end if i == len(offs) - 1 else ((c[0] + offs[i + 1][0]) / 2, (c[1] + offs[i + 1][1]) / 2)
                segs.append((c, e))
            for c, e in segs:
                for i in range(1, steps + 1):
                    t = i / steps
                    u = 1 - t
                    cur.append((u * u * pos[0] + 2 * u * t * c[0] + t * t * e[0], u * u * pos[1] + 2 * u * t * c[1] + t * t * e[1]))
                pos = e
        elif op in ("closePath", "endPath"):
            if len(cur) > 2:
                polys.append(cur)
            cur = []
    if len(cur) > 2:
        polys.append(cur)
    # drop a closing point equal to the first
    return [p[:-1] if p[0] == p[-1] else p for p in polys]


def area(p):
    return sum(p[i - 1][0] * p[i][1] - p[i][0] * p[i - 1][1] for i in range(len(p))) / 2


def inside(pt, poly):
    x, y = pt
    c = False
    for i in range(len(poly)):
        (x1, y1), (x2, y2) = poly[i - 1], poly[i]
        if (y1 > y) != (y2 > y) and x < (x2 - x1) * (y - y1) / (y2 - y1) + x1:
            c = not c
    return c


def probe(poly):
    """A point inside the polygon: near its first edge, a hair to the inner side."""
    a2 = area(poly)
    (x0, y0), (x1, y1) = poly[0], poly[1]
    mx, my = (x0 + x1) / 2, (y0 + y1) / 2
    ln = math.hypot(x1 - x0, y1 - y0) or 1
    s = 1 if a2 > 0 else -1
    # left normal in y-up is inside for counter-clockwise
    return (mx - (y1 - y0) / ln * 0.5 * s, my + (x1 - x0) / ln * 0.5 * s)


def read_svg(path):
    from fontTools.pens.recordingPen import RecordingPen
    from fontTools.svgLib.path import parse_path
    root = ET.parse(path).getroot()
    vb = [float(v) for v in re.split(r"[ ,]+", root.get("viewBox").strip())]
    pieces = []
    for el in root.iter():
        if not el.tag.endswith("path"):
            continue
        rec = RecordingPen()
        parse_path(el.get("d"), rec)
        polys = flatten(rec.value)
        press = el.get("id") == "press" or (el.get("fill") or "").upper() in ("#FF0000", "#F00", "RED")
        pieces.append((polys, press))
    return vb, pieces


def to_font(polys, dx):
    """SVG polygons of one <path> -> font contours, even-odd within the path, filled clockwise (y up)."""
    fp = [[(x + dx, BASELINE - y) for x, y in p] for p in polys]
    out = []
    for i, p in enumerate(fp):
        q = probe(p)
        depth = sum(1 for j, o in enumerate(fp) if j != i and inside(q, o))
        cw = area(p) < 0
        want_cw = depth % 2 == 0
        out.append(p if cw == want_cw else p[::-1])
    return out


def glyph(contours):
    from fontTools.pens.ttGlyphPen import TTGlyphPen
    pen = TTGlyphPen(None)
    for c in contours:
        pts = [(round(x), round(y)) for x, y in c]
        dedup = [p for i, p in enumerate(pts) if p != pts[i - 1]]
        if len(dedup) < 3:
            continue
        pen.moveTo(dedup[0])
        for p in dedup[1:]:
            pen.lineTo(p)
        pen.closePath()
    return pen.glyph()


def build(dirname, out, suffix=""):
    from fontTools.fontBuilder import FontBuilder
    order = [".notdef"]
    glyphs, metrics, cmap = {}, {}, {}
    from fontTools.pens.ttGlyphPen import TTGlyphPen
    glyphs[".notdef"] = TTGlyphPen(None).glyph()
    metrics[".notdef"] = (500, 0)
    for n, a in enumerate(ACTIONS):
        vb, pieces = read_svg(os.path.join(dirname, f"mouse_{a}{suffix}.svg"))
        w = vb[2]
        # more room on the right: the chip's label follows the mouse
        adv = round(w + SIDE + GAP)
        full, press = [], []
        for polys, pr in pieces:
            c = to_font(polys, SIDE - vb[0])
            full += c
            if pr:
                press += to_font(polys, SIDE - vb[0] - adv)
        gn, pn = f"mouse_{a}", f"mouse_{a}_press"
        order += [gn, pn]
        glyphs[gn], glyphs[pn] = glyph(full), glyph(press)
        metrics[gn] = (adv, SIDE)
        metrics[pn] = (0, -adv + SIDE)
        cmap[BASE + n], cmap[PRESS + n] = gn, pn
    for name, code in (("chip_l", CHIP_L), ("chip_r", CHIP_R)):
        order.append(name)
        glyphs[name] = TTGlyphPen(None).glyph()
        metrics[name] = (CHIP_PAD, 0)
        cmap[code] = name
    fb = FontBuilder(UPM, isTTF=True)
    fb.setupGlyphOrder(order)
    fb.setupCharacterMap(cmap)
    fb.setupGlyf(glyphs)
    # left side bearings from the outlines
    hm = {}
    for g in order:
        gl = fb.font["glyf"][g]
        gl.recalcBounds(fb.font["glyf"])
        hm[g] = (metrics[g][0], getattr(gl, "xMin", 0))
    fb.setupHorizontalMetrics(hm)
    fb.setupHorizontalHeader(ascent=ASC, descent=DESC)
    fb.setupNameTable({"familyName": "Rusty Hammer Mouse", "styleName": "Regular"})
    fb.setupOS2(sTypoAscender=ASC, sTypoDescender=DESC, usWinAscent=ASC, usWinDescent=-DESC, sCapHeight=689, sxHeight=527)
    fb.setupPost()
    fb.save(out)
    print("written", out, "glyphs", len(order))


if __name__ == "__main__":
    if len(sys.argv) >= 3 and sys.argv[1] == "draw":
        draw(sys.argv[2], sys.argv[3] if len(sys.argv) > 3 else "")
    elif len(sys.argv) >= 4 and sys.argv[1] == "build":
        build(sys.argv[2], sys.argv[3], sys.argv[4] if len(sys.argv) > 4 else "")
    else:
        print(__doc__)
        sys.exit(2)
