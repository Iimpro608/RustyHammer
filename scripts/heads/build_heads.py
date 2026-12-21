"""Builds the heads the editor shows for the others in В«РћРЅР»Р°Р№РЅВ»: <out>/head_NN.glb, <out>/heads.json and the
textures they share in <out>/tex/ (one file per distinct picture, named by its content).

args: <out dir> [seeds, e.g. 1001-1020 or 1001,1005] [skin texture px, default 512]

Each GLB is plain glTF 2.0: one node per part (skin, eyes, brows, lashes, teeth, tongue, hair), unlit materials,
textures by relative uri, and three morph targets where a part moves: blink, open (jaw) and smile, stored sparse.
Units are metres, +Y up, the face looks along +Z, the origin is between the eyes.
"""
import hashlib, json, math, os, re, struct, sys, time

import bpy
import numpy as np

sys.path.insert(0, os.path.dirname(__file__))
import heads
import bl_ext.user_default.mpfb as _mpfb

argv = sys.argv[sys.argv.index("--") + 1:]
OUT = argv[0]


def parse_seeds(s):
    out = []
    for part in s.split(","):
        if "-" in part:
            a, b = part.split("-")
            out += list(range(int(a), int(b) + 1))
        else:
            out.append(int(part))
    return out


SEEDS = parse_seeds(argv[1]) if len(argv) > 1 else list(range(1001, 1021))
SKIN_PX = int(argv[2]) if len(argv) > 2 else 512
MODE = "caricature"
_EXT = os.path.dirname(_mpfb.__file__)
# the asset packs go to the extension's user folder, the base data stays beside the code
DATAS = [os.path.join(os.path.dirname(os.path.dirname(_EXT)), ".user", "user_default", "mpfb", "data"), os.path.join(_EXT, "data")]
TEX = os.path.join(OUT, "tex")
os.makedirs(TEX, exist_ok=True)

UNITS = ["eyeBlinkLeft", "eyeBlinkRight", "jawOpen", "mouthSmileLeft", "mouthSmileRight"]
# what the editor animates, made of the face units above
TARGETS = {"blink": ["eyeBlinkLeft", "eyeBlinkRight"], "open": ["jawOpen"], "smile": ["mouthSmileLeft", "mouthSmileRight"]}
# parts with far more triangles than they show: kept share of them
DECIMATE = {"teeth": 0.15}
EYE_TEX = {"brown": "brown", "dark": "brown", "hazel": "brownlight", "green": "green", "blue": "blue", "grey": "grey"}
# part: texture size, alpha cut, greyscale (tinted by the material colour)
PARTS = {"skin": (SKIN_PX, False, False), "eyes": (256, False, False), "teeth": (128, False, False),
         "tongue": (128, False, False), "brows": (256, True, True), "lashes": (128, True, True), "hair": (512, True, True)}


def role(ob, bm, spec):
    if ob is bm:
        return "skin"
    n = ob.name.lower()
    for key, r in (("low-poly", "eyes"), ("eyebrow", "brows"), ("eyelash", "lashes"), ("teeth", "teeth"), ("tongue", "tongue")):
        if key in n:
            return r
    if spec["hair"] and spec["hair"] in n:
        return "hair"
    return None


def bake_keep_expressions(ob):
    """Basis := current mix of the modelling keys; the '!ex-' keys come back as offsets per editor target."""
    sk = ob.data.shape_keys
    n = len(ob.data.vertices)
    if not sk:
        co = np.empty(n * 3)
        ob.data.vertices.foreach_get("co", co)
        return co.reshape(-1, 3), {}
    for k in sk.key_blocks:
        if k.name.startswith("!ex-"):
            k.value = 0.0
    base, mixed = heads.mixed_coords(ob)
    units = {}
    for k in sk.key_blocks:
        if k.name.startswith("!ex-"):
            a = np.empty(n * 3)
            k.data.foreach_get("co", a)
            units[k.name[4:]] = a.reshape(-1, 3) - base
    ob.shape_key_clear()
    ob.data.vertices.foreach_set("co", mixed.ravel())
    ob.data.update()
    out = {}
    for name, parts in TARGETS.items():
        d = sum((units[u] for u in parts if u in units), np.zeros((n, 3)))
        if np.abs(d).max() > 2e-5:
            out[name] = d
    return mixed, out


# ---------------------------------------------------------------- textures

_px_cache = {}


def pixels(img):
    """(h, w, 4) float array as stored (sRGB-encoded for 8-bit pictures), row 0 at the bottom."""
    if img.name not in _px_cache:
        w, h = img.size
        if w * h == 0:
            # a picture not drawn yet reads 0 x 0 until it is loaded
            img.reload()
            w, h = img.size
        if w * h == 0:
            raise RuntimeError(f"cannot read {img.filepath}")
        a = np.empty(w * h * 4, np.float32)
        img.pixels.foreach_get(a)
        _px_cache[img.name] = a.reshape(h, w, 4)
    return _px_cache[img.name]


_loaded = {}


def load_image(path):
    if path not in _loaded:
        img = bpy.data.images.load(path, check_existing=False)
        img.use_fake_user = True
        _loaded[path] = img
    return _loaded[path]


def srgb_to_lin(c):
    return np.where(c <= 0.04045, c / 12.92, ((c + 0.055) / 1.055) ** 2.4)


def lin_to_srgb(c):
    return np.where(c <= 0.0031308, c * 12.92, 1.055 * np.power(np.maximum(c, 0), 1 / 2.4) - 0.055)


def save_picture(px, size, alpha, grey):
    """Scale to fit `size`, write once under the hash of its bytes; returns the uri relative to the GLB."""
    if grey:
        lin = srgb_to_lin(px[..., :3])
        y = lin @ np.array([0.2126, 0.7152, 0.0722], np.float32)
        px = px.copy()
        px[..., :3] = lin_to_srgb(y)[..., None]
    h, w = px.shape[:2]
    img = bpy.data.images.new("_out", w, h, alpha=alpha)
    img.pixels.foreach_set(np.ascontiguousarray(px, np.float32).ravel())
    k = size / max(w, h)
    if k < 1:
        img.scale(max(1, round(w * k)), max(1, round(h * k)))
    ext = "png" if alpha else "jpg"
    tmp = os.path.join(TEX, "_tmp." + ext)
    img.filepath_raw = tmp
    img.file_format = "PNG" if alpha else "JPEG"
    if alpha:
        img.save()
    else:
        img.save(quality=88)
    bpy.data.images.remove(img)
    with open(tmp, "rb") as f:
        data = f.read()
    name = hashlib.sha1(data).hexdigest()[:12] + "." + ext
    dst = os.path.join(TEX, name)
    if os.path.exists(dst):
        os.remove(tmp)
    else:
        os.replace(tmp, dst)
    return "tex/" + name


def material_image(ob):
    m = ob.material_slots[0].material if ob.material_slots else None
    if m is None or not m.node_tree:
        return None
    n = m.node_tree.nodes.get("diffuseTexture")
    if n is not None and n.image is not None:
        return n.image
    imgs = [n.image for n in heads._walk_nodes(m.node_tree) if n.type == "TEX_IMAGE" and n.image]
    return next((i for i in imgs if "diffuse" in i.name.lower()), imgs[0] if imgs else None)


def hair_factor(rgb):
    # as heads.tint_hair_material: the brightest channel lifted, the hue kept
    m = max(rgb)
    k = min(1.0, m * 2.2) / m
    return [rgb[0] * k, rgb[1] * k, rgb[2] * k, 1.0]


# ---------------------------------------------------------------- glTF

class Glb:
    def __init__(self):
        self.bin = bytearray()
        self.j = {"asset": {"version": "2.0", "generator": "rusty-hammer scripts/heads/build_heads.py"},
                  "extensionsUsed": ["KHR_materials_unlit"], "scene": 0, "scenes": [{"nodes": []}], "nodes": [],
                  "meshes": [], "materials": [], "textures": [], "images": [], "samplers": [
                      {"magFilter": 9729, "minFilter": 9987, "wrapS": 33071, "wrapT": 33071}],
                  "accessors": [], "bufferViews": [], "buffers": []}
        self.images = {}

    def view(self, data, target=None):
        while len(self.bin) % 4:
            self.bin.append(0)
        v = {"buffer": 0, "byteOffset": len(self.bin), "byteLength": len(data)}
        if target:
            v["target"] = target
        self.bin += data
        self.j["bufferViews"].append(v)
        return len(self.j["bufferViews"]) - 1

    def accessor(self, arr, kind, target=None, minmax=False):
        arr = np.ascontiguousarray(arr)
        ctype = {np.dtype(np.float32): 5126, np.dtype(np.uint32): 5125, np.dtype(np.uint16): 5123}[arr.dtype]
        a = {"bufferView": self.view(arr.tobytes(), target), "componentType": ctype, "count": len(arr), "type": kind}
        if minmax:
            a["min"] = arr.min(0).tolist()
            a["max"] = arr.max(0).tolist()
        self.j["accessors"].append(a)
        return len(self.j["accessors"]) - 1

    def sparse_vec3(self, d, count):
        """Morph offsets with only the moving vertices stored."""
        idx = np.nonzero(np.abs(d).max(1) > 1e-6)[0].astype(np.uint32)
        vals = np.ascontiguousarray(d[idx], np.float32)
        a = {"componentType": 5126, "count": count, "type": "VEC3",
             "min": (d.min(0)).tolist(), "max": (d.max(0)).tolist(),
             "sparse": {"count": int(len(idx)), "indices": {"bufferView": self.view(idx.tobytes()), "componentType": 5125},
                        "values": {"bufferView": self.view(vals.tobytes())}}}
        self.j["accessors"].append(a)
        return len(self.j["accessors"]) - 1

    def material(self, name, uri, factor, alpha):
        if uri not in self.images:
            self.j["images"].append({"uri": uri})
            self.j["textures"].append({"sampler": 0, "source": len(self.j["images"]) - 1})
            self.images[uri] = len(self.j["textures"]) - 1
        m = {"name": name, "pbrMetallicRoughness": {"baseColorTexture": {"index": self.images[uri]},
                                                     "baseColorFactor": [round(float(x), 5) for x in factor],
                                                     "metallicFactor": 0.0, "roughnessFactor": 1.0},
             "doubleSided": True, "extensions": {"KHR_materials_unlit": {}}}
        if alpha:
            m["alphaMode"] = "MASK"
            m["alphaCutoff"] = 0.5
        self.j["materials"].append(m)
        return len(self.j["materials"]) - 1

    def part(self, name, pos, nrm, uv, tri, targets, mat):
        n = len(pos)
        prim = {"attributes": {"POSITION": self.accessor(pos.astype(np.float32), "VEC3", 34962, True),
                               "NORMAL": self.accessor(nrm.astype(np.float32), "VEC3", 34962),
                               "TEXCOORD_0": self.accessor(uv.astype(np.float32), "VEC2", 34962)},
                "indices": self.accessor(tri.astype(np.uint16 if n < 65536 else np.uint32).ravel(), "SCALAR", 34963),
                "material": mat}
        mesh = {"name": name, "primitives": [prim]}
        if targets:
            prim["targets"] = [{"POSITION": self.sparse_vec3(d.astype(np.float32), n)} for d in targets.values()]
            mesh["weights"] = [0.0] * len(targets)
            mesh["extras"] = {"targetNames": list(targets)}
        self.j["meshes"].append(mesh)
        self.j["nodes"].append({"name": name, "mesh": len(self.j["meshes"]) - 1})
        self.j["scenes"][0]["nodes"].append(len(self.j["nodes"]) - 1)

    def write(self, path, extras):
        assert path.endswith(".glb") and os.path.dirname(os.path.abspath(path)) == os.path.abspath(OUT), path
        self.j["asset"]["extras"] = extras
        for k in ("textures", "images"):
            if not self.j[k]:
                del self.j[k]
        while len(self.bin) % 4:
            self.bin.append(0)
        self.j["buffers"] = [{"byteLength": len(self.bin)}]
        js = json.dumps(self.j, separators=(",", ":")).encode()
        js += b" " * (-len(js) % 4)
        total = 12 + 8 + len(js) + 8 + len(self.bin)
        with open(path, "wb") as f:
            f.write(struct.pack("<III", 0x46546C67, 2, total))
            f.write(struct.pack("<II", len(js), 0x4E4F534A) + js)
            f.write(struct.pack("<II", len(self.bin), 0x004E4942) + bytes(self.bin))
        return total


# ---------------------------------------------------------------- one head

def to_gltf(p):
    # Blender Z-up, face to -Y  ->  glTF Y-up, face to +Z
    return np.stack([p[:, 0], p[:, 2], -p[:, 1]], 1)


def flatten(ob, co, targets):
    """Triangles with a vertex per distinct (vertex, uv) corner; positions and offsets in world space."""
    me = ob.data
    me.calc_loop_triangles()
    nt = len(me.loop_triangles)
    loops = np.empty(nt * 3, np.int64)
    me.loop_triangles.foreach_get("loops", loops)
    lv = np.empty(len(me.loops), np.int64)
    me.loops.foreach_get("vertex_index", lv)
    uvl = me.uv_layers.active
    luv = np.zeros((len(me.loops), 2))
    if uvl:
        a = np.empty(len(me.loops) * 2)
        uvl.data.foreach_get("uv", a)
        luv = a.reshape(-1, 2)
    vi = lv[loops]
    uv = luv[loops]
    key = np.round(uv * 65536).astype(np.int64)
    combo = np.stack([vi, key[:, 0], key[:, 1]], 1)
    uniq, first, inv = np.unique(combo, axis=0, return_index=True, return_inverse=True)
    src = vi[first]
    mw = np.array(ob.matrix_world)
    rot = mw[:3, :3]
    world = co @ rot.T + mw[:3, 3]
    me.vertices.foreach_set("co", co.ravel())
    me.update()
    vn = np.empty(len(me.vertices) * 3)
    me.vertices.foreach_get("normal", vn)
    vn = vn.reshape(-1, 3) @ np.linalg.inv(rot)
    vn /= np.maximum(np.linalg.norm(vn, axis=1, keepdims=True), 1e-9)
    offs = {k: (d @ rot.T)[src] for k, d in targets.items()}
    return world[src], vn[src], uv[first], inv.reshape(-1, 3), offs


def decimate(ob, co, targets, ratio):
    """Fewer triangles; each new vertex takes the morph offsets of the nearest old one."""
    from mathutils import kdtree
    me = ob.data
    me.vertices.foreach_set("co", co.ravel())
    me.update()
    mod = ob.modifiers.new("dec", "DECIMATE")
    mod.ratio = ratio
    ev = ob.evaluated_get(bpy.context.evaluated_depsgraph_get())
    new = bpy.data.meshes.new_from_object(ev)
    ob.modifiers.remove(mod)
    ob.data = new
    n = len(new.vertices)
    nco = np.empty(n * 3)
    new.vertices.foreach_get("co", nco)
    nco = nco.reshape(-1, 3)
    kd = kdtree.KDTree(len(co))
    for i, p in enumerate(co):
        kd.insert(p, i)
    kd.balance()
    near = np.array([kd.find(p)[1] for p in nco])
    return nco, {k: d[near] for k, d in targets.items()}


def pack_islands(px, uv, tri):
    """The head uses a few islands of the whole-body atlas: cut them out and pack them tight, so the texture
    size goes to the face. Returns the new picture and the UVs moved onto it."""
    h, w = px.shape[:2]
    n = len(uv)
    parent = np.arange(n)

    def find(a):
        while parent[a] != a:
            parent[a] = parent[parent[a]]
            a = parent[a]
        return a
    for a, b, c in tri:
        ra, rb, rc = find(a), find(b), find(c)
        parent[rb] = ra
        parent[find(rc)] = ra
    roots = np.array([find(i) for i in range(n)])
    pad = 8
    rects = []
    for r in np.unique(roots):
        sel = np.nonzero(roots == r)[0]
        q = uv[sel] * [w, h]
        x0, y0 = np.floor(q.min(0)).astype(int) - pad
        x1, y1 = np.ceil(q.max(0)).astype(int) + pad
        rects.append([max(x0, 0), max(y0, 0), min(x1, w), min(y1, h), [sel]])
    # islands whose boxes overlap are cut out together
    merged = True
    while merged:
        merged = False
        for i in range(len(rects)):
            for j in range(i + 1, len(rects)):
                a, b = rects[i], rects[j]
                if a[0] < b[2] and b[0] < a[2] and a[1] < b[3] and b[1] < a[3]:
                    rects[i] = [min(a[0], b[0]), min(a[1], b[1]), max(a[2], b[2]), max(a[3], b[3]), a[4] + b[4]]
                    del rects[j]
                    merged = True
                    break
            if merged:
                break
    # columns as tall as the tallest island (the face), filled top to bottom
    rects.sort(key=lambda r: r[3] - r[1], reverse=True)
    height = rects[0][3] - rects[0][1]
    x = y = col = 0
    place = []
    for r in rects:
        rw, rh = r[2] - r[0], r[3] - r[1]
        if y + rh > height:
            x, y, col = x + col, 0, 0
        place.append((x, y))
        y += rh
        col = max(col, rw)
    width = x + col
    fill = np.median(px[px[..., :3].sum(-1) > 0.15], 0) if (px[..., :3].sum(-1) > 0.15).any() else np.array([0.5, 0.4, 0.35, 1])
    out = np.empty((height, width, 4), np.float32)
    out[:] = fill
    new_uv = uv.copy()
    for (ox, oy), r in zip(place, rects):
        x0, y0, x1, y1 = r[:4]
        out[oy:oy + (y1 - y0), ox:ox + (x1 - x0)] = px[y0:y1, x0:x1]
        for sel in r[4]:
            new_uv[sel] = (uv[sel] * [w, h] - [x0, y0] + [ox, oy]) / [width, height]
    print("   skin islands", len(rects), "packed", width, "x", height, "from", w, "x", h)
    return out, new_uv


def export_head(seed, path):
    heads.clear_scene()
    spec = heads.make_spec(seed, MODE)
    bm = heads.build(spec)
    heads.add_expression_keys(bm, UNITS)
    heads.cut_head_only(bm, spec)
    obs = [bm] + heads.children(bm)
    parts = []
    for ob in obs:
        r = role(ob, bm, spec)
        if r is None:
            print("SKIP", ob.name)
            continue
        for m in list(ob.modifiers):
            ob.modifiers.remove(m)
        co, targets = bake_keep_expressions(ob)
        if r == "hair":
            targets = {}
        if r in DECIMATE:
            co, targets = decimate(ob, co, targets, DECIMATE[r])
        pos, nrm, uv, tri, offs = flatten(ob, co, targets)
        parts.append((r, ob, pos, nrm, uv, tri, offs))
    eyes = next(p for p in parts if p[0] == "eyes")
    centre = (eyes[2].min(0) + eyes[2].max(0)) / 2
    g = Glb()
    stats = []
    for r, ob, pos, nrm, uv, tri, offs in parts:
        size, alpha, grey = PARTS[r]
        factor = [1.0, 1.0, 1.0, 1.0]
        if r == "eyes":
            rel = os.path.join("eyes", "materials", EYE_TEX[spec["eye_color"]] + "_eye.png")
            src = next((os.path.join(d, rel) for d in DATAS if os.path.isfile(os.path.join(d, rel))), None)
            if src is None:
                raise RuntimeError(f"no {rel} in {DATAS}")
            px = pixels(load_image(src))
        else:
            img = material_image(ob)
            if img is None:
                raise RuntimeError(f"{seed}: no picture on {ob.name}")
            px = pixels(img)
        if r == "skin":
            px, uv = pack_islands(px, uv, tri)
        if r in ("hair", "brows"):
            factor = hair_factor(heads.HAIR_COLORS[spec["hair_color"]])
        elif r == "lashes":
            factor = hair_factor((0.02, 0.02, 0.02))
        uri = save_picture(px, size, alpha, grey)
        mat = g.material(r, uri, factor, alpha)
        p = to_gltf(pos - centre)
        n = to_gltf(nrm)
        t = np.stack([uv[:, 0], 1.0 - uv[:, 1]], 1)
        o = {k: to_gltf(d) for k, d in offs.items()}
        g.part(r, p, n, t, tri, o, mat)
        stats.append((r, len(p), len(tri), list(o)))
    skin = next(p for p in parts if p[0] == "skin")
    sp = to_gltf(skin[2] - centre)
    extras = {"seed": seed, "skin": spec["skin"], "hair": spec["hair"], "hair_color": spec["hair_color"],
              "eye_color": spec["eye_color"], "skin_min": sp.min(0).round(4).tolist(), "skin_max": sp.max(0).round(4).tolist()}
    total = g.write(path, extras)
    return spec, stats, total


index = {"version": 1, "units": "metres; +Y up, face along +Z, origin between the eyes",
         "license": "MakeHuman / MPFB system assets, CC0 1.0", "heads": []}
t_all = time.time()
for k, seed in enumerate(SEEDS):
    t0 = time.time()
    name = f"head_{k + 1:02d}.glb"
    spec, stats, total = export_head(seed, os.path.join(OUT, name))
    index["heads"].append({"file": name, "seed": seed})
    print(f"HEAD {name} seed {seed} {spec['skin']} hair={spec['hair'] or '-'} eyes={spec['eye_color']} "
          f"{total / 1e3:.0f} kB {time.time() - t0:.1f}s")
    for s in stats:
        print("   %-7s verts %6d tris %6d targets %s" % s)
with open(os.path.join(OUT, "heads.json"), "w", encoding="utf-8", newline="\n") as f:
    json.dump(index, f, indent=1, ensure_ascii=False)
    f.write("\n")
sz = sum(os.path.getsize(os.path.join(OUT, n)) for n in os.listdir(OUT) if n.endswith(".glb"))
tx = sum(os.path.getsize(os.path.join(TEX, n)) for n in os.listdir(TEX))
print(f"DONE {len(SEEDS)} heads, glb {sz / 1e6:.2f} MB, textures {len(os.listdir(TEX))} files {tx / 1e6:.2f} MB, {time.time() - t_all:.0f}s")
