"""Render a contact sheet of seeded heads.

args: <out.png> <mode normal|caricature> <look real|flat> <seeds comma list> [tile px] [cols]
      or: <out.png> expressions <look> <seeds> [tile] — one row per seed, columns = expressions
"""
import math, os, sys, time

import bpy
import numpy as np
from mathutils import Vector

sys.path.insert(0, os.path.dirname(__file__))
import heads
import font

argv = sys.argv[sys.argv.index("--") + 1:]
OUT, MODE, LOOK = argv[0], argv[1], argv[2]
# a seed may carry a hair to try on it: 1001:ponytail01 ("1001:" for none)
SEEDS = [(int(s.split(":")[0]), s.split(":")[1] if ":" in s else None) for s in argv[3].split(",")]
TILE = int(argv[4]) if len(argv) > 4 else 400
COLS = int(argv[5]) if len(argv) > 5 else 5
TMP = os.path.join(os.path.dirname(OUT), "_tiles")
os.makedirs(TMP, exist_ok=True)

EXPRS = [("neutral", {}), ("blink", {"eyeBlinkLeft": 1, "eyeBlinkRight": 1}),
         ("mouth open", {"jawOpen": 1.0, "mouthFunnel": 0.2}),
         ("tongue", {"jawOpen": 0.55, "tongueOut": 1.0}),
         ("look side", {"eyeLookOutLeft": 1, "eyeLookInRight": 1})]


def setup_scene():
    sc = bpy.context.scene
    for o in list(bpy.data.objects):
        bpy.data.objects.remove(o, do_unlink=True)
    eng = [e.identifier for e in bpy.types.RenderSettings.bl_rna.properties["engine"].enum_items]
    sc.render.engine = "BLENDER_EEVEE" if "BLENDER_EEVEE" in eng else "BLENDER_EEVEE_NEXT"
    sc.eevee.taa_render_samples = 32
    sc.render.resolution_x = sc.render.resolution_y = TILE
    sc.render.film_transparent = False
    sc.render.image_settings.file_format = "PNG"
    sc.view_settings.view_transform = "AgX" if LOOK == "real" else "Standard"
    if LOOK == "real":
        sc.view_settings.look = "None"
    w = bpy.data.worlds.new("w") if not sc.world else sc.world
    sc.world = w
    w.use_nodes = True
    bg = w.node_tree.nodes.get("Background")
    bg.inputs[0].default_value = (0.42, 0.44, 0.46, 1)
    bg.inputs[1].default_value = 0.45
    cam = bpy.data.objects.new("cam", bpy.data.cameras.new("cam"))
    cam.data.lens = 85
    cam["keep"] = True
    sc.collection.objects.link(cam)
    sc.camera = cam

    def light(name, kind, energy, loc, size=0.5, color=(1, 1, 1)):
        l = bpy.data.lights.new(name, kind)
        l.energy = energy
        l.color = color
        if kind == "AREA":
            l.size = size
        o = bpy.data.objects.new(name, l)
        o.location = loc
        o["keep"] = True
        sc.collection.objects.link(o)
        return o
    return cam, light


cam, light = setup_scene()
rigs = []


def aim(obj, target):
    d = Vector(target) - obj.location
    obj.rotation_euler = d.to_track_quat("-Z", "Y").to_euler()


def place(center, size):
    # three-quarter view from the human's right-front, slightly above
    az = math.radians(32)
    dist = size * 3.1
    cam.location = Vector(center) + Vector((math.sin(az) * dist, -math.cos(az) * dist, size * 0.35))
    aim(cam, center)
    for o in [o for o in bpy.data.objects if o.type == "LIGHT"]:
        bpy.data.objects.remove(o, do_unlink=True)
    c = Vector(center)
    for name, energy, off, size_ in [("key", 22, (0.9, -1.0, 0.8), 0.8), ("fill", 7, (-1.0, -0.9, 0.1), 1.2),
                                     ("rim", 25, (-0.6, 1.1, 0.7), 0.6)]:
        o = light(name, "AREA", energy, c + Vector(off), size_)
        aim(o, c)


def render(path):
    bpy.context.scene.render.filepath = path
    bpy.ops.render.render(write_still=True)


def load_png(path):
    img = bpy.data.images.load(path)
    a = np.empty(img.size[0] * img.size[1] * 4, np.float32)
    img.pixels.foreach_get(a)
    a = a.reshape(img.size[1], img.size[0], 4)
    bpy.data.images.remove(img)
    return a


def frame_head(bm):
    lo, hi = heads.head_bounds(bm)
    # fixed framing size so caricature proportions stay visible; centred on the head
    center = ((lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2, (lo[2] + hi[2]) / 2 + 0.015)
    size = max(0.26, (hi[2] - lo[2]) * 1.05)
    place(center, size)


times = []
specs = []
tiles = []
labels = []
for seed, try_hair in SEEDS:
    t0 = time.time()
    heads.clear_scene()
    mode = "caricature" if MODE in ("caricature", "expressions") else "normal"
    spec = heads.make_spec(seed, mode)
    if try_hair is not None:
        spec["hair"] = try_hair
    bm = heads.build(spec)
    heads.apply_colors(bm, spec)
    if MODE == "expressions":
        heads.add_expression_keys(bm)
    heads.cut_head_only(bm, spec)
    for ob in [bm] + heads.children(bm):
        for p in ob.data.polygons:
            p.use_smooth = True
    sub = bm.modifiers.new("sub", "SUBSURF")
    sub.levels = 0
    sub.render_levels = 1
    if LOOK == "flat":
        heads.apply_flat(bm, spec)
    t_build = time.time() - t0
    frame_head(bm)
    print("SPEC", seed, spec["skin"], spec["hair"], spec["beard"], spec["hair_color"], spec["eye_color"],
          "cats", spec["n_categories"], "targets", len(spec["targets"]), "feats", spec["features"])
    if MODE == "expressions":
        for ename, vals in EXPRS:
            heads.set_expression(bm, vals)
            p = os.path.join(TMP, f"e{seed}_{ename.replace(' ', '_')}.png")
            render(p)
            tiles.append(load_png(p))
            labels.append(f"#{seed} {ename}")
    else:
        p = os.path.join(TMP, f"{MODE}_{LOOK}_{seed}.png")
        render(p)
        tiles.append(load_png(p))
        labels.append(f"#{seed}" if try_hair is None else f"#{seed} {try_hair or 'bald'}")
    specs.append(spec)
    times.append((t_build, time.time() - t0))
    print(f"TIME seed {seed}: build {t_build:.2f}s total {time.time() - t0:.2f}s")

cols = len(EXPRS) if MODE == "expressions" else COLS
rows = math.ceil(len(tiles) / cols)
sheet = np.ones((rows * TILE, cols * TILE, 4), np.float32)
for i, (t, lab) in enumerate(zip(tiles, labels)):
    r, c = divmod(i, cols)
    y0 = (rows - 1 - r) * TILE  # Blender images are bottom-up
    t = t.copy()
    font.draw(t, lab, 8, TILE - 10, scale=3)
    t[:, :2] = t[-2:] = 0.25
    sheet[y0:y0 + TILE, c * TILE:(c + 1) * TILE] = t
import json
with open(OUT[:-4] + ".json", "w", encoding="utf-8") as f:
    json.dump(specs, f, indent=1)
img = bpy.data.images.new("sheet", cols * TILE, rows * TILE, alpha=True)
img.pixels.foreach_set(sheet.ravel())
img.filepath_raw = OUT
img.file_format = "PNG"
img.save()
print("SHEET", OUT, "avg build %.2fs, avg build+render %.2fs" % (np.mean([a for a, b in times]), np.mean([b for a, b in times])))
