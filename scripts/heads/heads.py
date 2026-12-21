"""Seeded MPFB head generator: build, tint, expressions, neck cut, flat materials."""
import hashlib, json, math, os, random

import bmesh
from mathutils import Vector
import bpy
import numpy as np

import bl_ext.user_default.mpfb as _mpfb
from bl_ext.user_default.mpfb.services.humanservice import HumanService
from bl_ext.user_default.mpfb.services.faceservice import FaceService
from bl_ext.user_default.mpfb.services.assetservice import AssetService
from bl_ext.user_default.mpfb.entities.clothes.mhclo import Mhclo
from bl_ext.user_default.mpfb.services.clothesservice import ClothesService

SKIN_MODEL = "ENHANCED"
SECTIONS = ["head", "nose", "eyes", "ears", "mouth", "chin", "cheek", "forehead", "eyebrows", "neck"]
SKIP = ("trans-in-out", "head-trans", "head-angle", "measure-neck-height", "neck-trans", "head-age")

with open(os.path.join(os.path.dirname(_mpfb.__file__), "data", "targets", "target.json"), encoding="utf-8") as f:
    _TJ = json.load(f)
CATS = {}
for sec in SECTIONS:
    for c in _TJ[sec]["categories"]:
        if not any(s in c["name"] for s in SKIP):
            CATS[c["name"]] = c

# (category, allowed signs) — the features a caricaturist would push
CARICATURE = [
    ("nose-scale-vert-decr-incr", [1]), ("nose-scale-horiz-decr-incr", [1]), ("nose-scale-depth-decr-incr", [1]),
    ("nose-volume-decr-incr", [1]), ("nose-hump-decr-incr", [1]), ("nose-point-down-up", [-1, 1]),
    ("eye-scale-decr-incr", [1, 1, -0.55]), ("ear-scale-decr-incr", [1]), ("ear-flap-decr-incr", [1]),
    ("ear-shape-pointed-triangle", [1]), ("chin-width-decr-incr", [1]), ("chin-prominent-decr-incr", [1, -1]),
    ("chin-prognathism-decr-incr", [1]), ("head-square", [1]), ("head-fat-decr-incr", [1]),
    ("head-scale-vert-decr-incr", [1, -1]), ("head-scale-horiz-decr-incr", [1, -1]),
    ("mouth-scale-horiz-decr-incr", [1, -1]), ("mouth-lowerlip-volume-decr-incr", [1]),
    ("mouth-upperlip-volume-decr-incr", [1]), ("forehead-scale-vert-decr-incr", [1]),
    ("forehead-nubian-decr-incr", [1]), ("cheek-volume-decr-incr", [1]), ("cheek-bones-decr-incr", [1]),
    ("neck-double-decr-incr", [1]), ("eyebrows-angle-down-up", [1, -1]), ("head-invertedtriangular", [1]),
]

HAIR_M = ["short01", "short02", "short04", "afro01", "", "", "long01", "short02"]
HAIR_F = ["bob02", "braid01", "long01", "ponytail01", "afro01", "short02"]
BAD_HAIR = ("braid01", "long01")
# caricature seeds whose drawn hair sits badly on their skull: a notch in the fringe, a cone, a cut-off top
HAIR_FIX = {1001: "short02", 1012: "ponytail01", 1020: "short01"}
EYE_BOOST = 0.35  # eye-scale slider added to every head: eyes read better at game distance
BEARDS = ["wdg_scruffy_beard", "rehmanpolanski_beard_viking", "rehmanpolanski_moustache_viking",
          "grinsegold_beard_sigmund_wip", "culturalibre_faun_beard"]
HAIR_COLORS = {"black": (0.02, 0.018, 0.016), "dark brown": (0.06, 0.035, 0.02), "brown": (0.16, 0.08, 0.035),
               "auburn": (0.25, 0.07, 0.025), "ginger": (0.55, 0.17, 0.04), "blond": (0.85, 0.52, 0.16),
               "platinum": (0.85, 0.8, 0.68), "grey": (0.45, 0.45, 0.45)}
EYE_COLORS = {"brown": (0.12, 0.05, 0.015), "dark": (0.04, 0.02, 0.01), "hazel": (0.25, 0.17, 0.05),
              "green": (0.1, 0.3, 0.1), "blue": (0.15, 0.35, 0.8), "grey": (0.35, 0.4, 0.45)}

EXPR_UNITS = ["eyeBlinkLeft", "eyeBlinkRight", "jawOpen", "tongueOut", "eyeLookOutLeft", "eyeLookInRight",
              "eyeLookInLeft", "eyeLookOutRight", "mouthFunnel", "mouthSmileLeft", "mouthSmileRight"]


def _cat_targets(cat, value):
    """Category slider value (signed) -> [(target, weight)]."""
    op = cat.get("opposites", {})
    if not any(op.values()):
        return [(cat["targets"][0], abs(value))] if value > 0 else []
    side = "positive" if value > 0 else "negative"
    if cat["has_left_and_right"]:
        return [(op[f"{side}-left"], abs(value)), (op[f"{side}-right"], abs(value))]
    return [(op[f"{side}-unsided"], abs(value))]


def _rng(seed, salt):
    # neighbouring integer seeds give visibly correlated first draws; hash them apart
    h = hashlib.sha256(f"{seed}:{salt}".encode()).digest()
    return random.Random(int.from_bytes(h[:8], "little"))


def make_spec(seed, mode="normal"):
    """Everything about a head, derived from the seed only. mode: normal | caricature."""
    r = _rng(seed, "face")
    gender = 1.0 if r.random() < 0.5 else 0.0
    age = r.uniform(0.45, 0.95)
    race = [r.random() * 0.35 for _ in range(3)]
    dom = r.randrange(3)
    race[dom] += 1.0
    s = sum(race)
    phen = {"gender": gender, "age": age, "muscle": r.uniform(0.3, 0.8), "weight": r.uniform(0.3, 0.9),
            "proportions": 0.5, "height": 0.5, "cupsize": 0.5, "firmness": 0.5,
            "race": {"african": race[0] / s, "asian": race[1] / s, "caucasian": race[2] / s}}
    cats = {}
    for name in sorted(CATS):
        if r.random() < 0.45:
            cats[name] = max(-0.8, min(0.8, r.gauss(0, 0.35)))
    rc = _rng(seed, "caricature")
    feats = []
    if mode == "caricature":
        cats = {k: v * 1.4 for k, v in cats.items()}
        for name, signs in rc.sample(CARICATURE, k=rc.randint(3, 5)):
            v = rc.uniform(1.5, 2.5) * rc.choice(signs)
            cats[name] = v
            feats.append((name, round(v, 2)))
    tall_skull = cats.get("forehead-nubian-decr-incr", 0) > 2.2
    cats["eye-scale-decr-incr"] = cats.get("eye-scale-decr-incr", 0.0) + EYE_BOOST
    targets = []
    for name, v in cats.items():
        for t, w in _cat_targets(CATS[name], v):
            if w > 0.01:
                targets.append({"target": t, "value": w})

    racename = ["african", "asian", "caucasian"][dom]
    agename = "young" if age < 0.62 else ("middleage" if age < 0.82 else "old")
    sex = "male" if gender > 0.5 else "female"
    skin = f"{agename}_{racename}_{sex}"
    hair = r.choice([h for h in (HAIR_M if sex == "male" else HAIR_F) if racename == "african" or h != "afro01"])
    beard = r.choice(BEARDS) if sex == "male" and r.random() < 0.45 else ""
    beard = ""  # no beards; the draw above stays so the other choices keep their values
    # Swapped after the draw, from a separate stream, so the rest of every head stays as it was:
    # braid01 and long01 leave holes or spikes on reshaped skulls, and loose hair turns into a cone on a tall one.
    rh = _rng(seed, "hair")
    if hair in BAD_HAIR:
        hair = rh.choice(["bob02", "ponytail01", "short02"] if sex == "female" else ["short02", "short04"])
    if tall_skull and hair:
        hair = "ponytail01" if sex == "female" else ""
    if mode == "caricature" and seed in HAIR_FIX:
        hair = HAIR_FIX[seed]
    if racename == "caucasian":
        hc = r.choice(list(HAIR_COLORS)[:7])
    else:
        hc = r.choice(["black", "black", "dark brown", "brown"])
    if agename == "old" and r.random() < 0.75:
        hc = r.choice(["grey", "platinum"])
    ec = r.choice(list(EYE_COLORS) if racename == "caucasian" else ["brown", "dark", "hazel"])
    return {"seed": seed, "mode": mode, "phenotype": phen, "targets": targets, "features": feats,
            "skin": skin, "hair": hair, "beard": beard, "hair_color": hc, "eye_color": ec,
            "eyebrows": f"eyebrow{r.randint(1, 12):03d}", "eyelashes": f"eyelashes0{r.randint(1, 4)}",
            "n_categories": len(cats)}


def build(spec):
    info = HumanService._create_default_human_info_dict()
    info.update({
        "phenotype": spec["phenotype"],
        "eyes": "low-poly/low-poly.mhclo",
        "eyebrows": f"{spec['eyebrows']}/{spec['eyebrows']}.mhclo",
        "eyelashes": f"{spec['eyelashes']}/{spec['eyelashes']}.mhclo",
        "teeth": "teeth_base/teeth_base.mhclo", "tongue": "tongue01/tongue01.mhclo",
        "hair": f"{spec['hair']}/{spec['hair']}.mhclo" if spec["hair"] else "",
        "skin_mhmat": f"{spec['skin']}/{spec['skin']}.mhmat",
        "skin_material_type": SKIN_MODEL, "eyes_material_type": "MAKESKIN",
        "targets": [], "alternative_materials": {}, "material_instances": "NEVER",
    })
    st = HumanService.get_default_deserialization_settings()
    st.update({"subdiv_levels": 0, "load_clothes": False, "feet_on_ground": False})
    # Targets are loaded by hand: MPFB clamps shape keys to [0,1], caricature needs more.
    bm = HumanService.create_human(True, True, True, False, 0.1, spec["phenotype"])
    from bl_ext.user_default.mpfb.services.targetservice import TargetService
    for t in spec["targets"]:
        path = TargetService.target_full_path(t["target"])
        if not path:
            print("no target", t["target"])
            continue
        sk = TargetService.load_target(bm, path, weight=0.0)
        sk.slider_max = 10.0
        sk.value = t["value"]
    HumanService._check_add_bodyparts(info, bm, subdiv_levels=0)
    if spec["beard"]:
        p = AssetService.find_asset_absolute_path(f"{spec['beard']}/{spec['beard']}.mhclo", "clothes")
        HumanService.add_mhclo_asset(p, bm, asset_type="Clothes", subdiv_levels=0, material_type="MAKESKIN")
    HumanService._set_skin(info, bm)
    return bm


def children(bm):
    return [o for o in bpy.data.objects if o.parent == bm and o.type == "MESH"]


def add_expression_keys(bm, units=EXPR_UNITS):
    """Load face units as '!ex-*' keys on the body and carry them to eyes/teeth/tongue/hair via MHCLO weights."""
    # set_expression skips loading a unit whose weight is exactly zero
    FaceService.set_expression(bm, {u: 1e-4 for u in units})
    FaceService.clear_expression(bm)
    keys = [k for k in bm.data.shape_keys.key_blocks if k.name.startswith("!ex-")]
    basis = np.array([v.co[:] for v in bm.data.vertices])
    for ch in children(bm):
        path = ClothesService.find_clothes_absolute_path(ch)
        if not path:
            continue
        m = Mhclo()
        m.load(path)
        n = len(ch.data.vertices)
        idx = np.zeros((n, 3), int)
        wts = np.zeros((n, 3))
        for vi, mp in m.verts.items():
            if vi < n:
                idx[vi] = mp["verts"]
                wts[vi] = mp["weights"]
        if not ch.data.shape_keys:
            ch.shape_key_add(name="Basis", from_mix=False)
        cco = np.array([v.co[:] for v in ch.data.vertices])
        # child object space may be scaled relative to the body; MPFB fits children in body space
        sc = np.array(ch.matrix_world.to_3x3().inverted() @ bm.matrix_world.to_3x3())
        for k in keys:
            kc = np.empty(len(k.data) * 3)
            k.data.foreach_get("co", kc)
            d = kc.reshape(-1, 3) - basis
            off = (d[idx] * wts[..., None]).sum(1) @ sc.T
            if np.abs(off).max() < 1e-5:
                continue
            nk = ch.shape_key_add(name=k.name, from_mix=False)
            nk.data.foreach_set("co", (cco + off).ravel())


def set_expression(bm, values):
    for ob in [bm] + children(bm):
        if ob.data.shape_keys:
            for k in ob.data.shape_keys.key_blocks:
                if k.name.startswith("!ex-"):
                    k.value = values.get(k.name[4:], 0.0)


def mixed_coords(ob):
    """Vertex positions with all shape keys applied (the Mask modifier would hide helpers in the evaluated mesh)."""
    n = len(ob.data.vertices)
    base = np.empty(n * 3)
    ob.data.vertices.foreach_get("co", base)
    base = base.reshape(-1, 3)
    out = base.copy()
    if ob.data.shape_keys:
        for k in ob.data.shape_keys.key_blocks[1:]:
            if k.value != 0 and not k.mute:
                kc = np.empty(n * 3)
                k.data.foreach_get("co", kc)
                out += k.value * (kc.reshape(-1, 3) - base)
    return base, out


def _neck_cut_z(bm, deformed=True):
    g = bm.vertex_groups.get("joint-neck").index
    idx = [v.index for v in bm.data.vertices if any(e.group == g for e in v.groups)]
    base, mixed = mixed_coords(bm)
    co = mixed if deformed else base
    return float(co[idx, 2].mean()) + 0.025


def cut_below_neck(bm, keep_helpers=False):
    """Delete body verts below the neck and the hidden helper geometry, and the same Z cut on attached meshes.

    The body is cut in its undeformed (basis) space so every head keeps the same topology;
    attached meshes are already fitted, so they are cut against the deformed neck height.
    """
    zc_base = _neck_cut_z(bm, deformed=False)
    zc = _neck_cut_z(bm, deformed=True)
    body = bm.vertex_groups["body"].index
    for ob in [bm] + children(bm):
        b = bmesh.new()
        b.from_mesh(ob.data)
        dl = b.verts.layers.deform.active
        cut = zc_base if ob is bm else zc
        kill = []
        for v in b.verts:
            if v.co.z < cut:
                kill.append(v)
            elif ob is bm and not keep_helpers and dl is not None and body not in v[dl]:
                kill.append(v)
        bmesh.ops.delete(b, geom=kill, context="VERTS")
        b.to_mesh(ob.data)
        b.free()
        ob.data.update()
    for m in list(bm.modifiers):
        if m.type == "MASK":
            bm.modifiers.remove(m)
    return zc


BEARD_DROP = 0.02  # how far a beard may hang below the lowest point of the head, metres


def cut_head_only(bm, spec):
    """Head without neck: cut along the head/neck skinning border, rounded cap underneath (see headcut.py)."""
    import headcut
    info = headcut.cut_head(bm)
    if spec.get("beard"):
        _, body = mixed_coords(bm)
        zmin = min((bm.matrix_world @ Vector(p)).z for p in body)
        for ch in children(bm):
            if spec["beard"] not in ch.name:
                continue
            mw = ch.matrix_world
            b = bmesh.new()
            b.from_mesh(ch.data)
            kill = [v for v in b.verts if (mw @ v.co).z < zmin - BEARD_DROP]
            bmesh.ops.delete(b, geom=kill, context="VERTS")
            b.to_mesh(ch.data)
            b.free()
            info["beard_trimmed"] = len(kill)
    return info


def tint_hair_material(mat, rgb):
    nt = mat.node_tree
    bsdf = next((n for n in nt.nodes if n.type == "BSDF_PRINCIPLED"), None)
    tex = nt.nodes.get("diffuseTexture")
    if not bsdf or not tex:
        return
    bw = nt.nodes.new("ShaderNodeRGBToBW")
    nt.links.new(tex.outputs["Color"], bw.inputs[0])
    mul = nt.nodes.new("ShaderNodeMix")
    mul.data_type = "RGBA"
    mul.blend_type = "MULTIPLY"
    mul.inputs["Factor"].default_value = 1.0
    nt.links.new(bw.outputs[0], mul.inputs[6])
    # keep the hue: scale so the brightest channel is at most 1
    m = max(rgb)
    k = min(1.0, m * 2.2) / m
    mul.inputs[7].default_value = (rgb[0] * k, rgb[1] * k, rgb[2] * k, 1)
    nt.links.new(mul.outputs[2], bsdf.inputs["Base Color"])


def set_eye_color(eyes, rgb):
    for s in eyes.material_slots:
        if not s.material:
            continue
        for n in s.material.node_tree.nodes:
            if n.type == "GROUP":
                for name in ("IrisMajorColor", "IrisMinorColor"):
                    if name in n.inputs:
                        k = 1.0 if name == "IrisMajorColor" else 0.45
                        n.inputs[name].default_value = (rgb[0] * k, rgb[1] * k, rgb[2] * k, 1)


def apply_colors(bm, spec):
    hc = HAIR_COLORS[spec["hair_color"]]
    for ch in children(bm):
        nm = ch.name.lower()
        if any(x in nm for x in ["eyebrow", "eyelash", spec["hair"] or "@@", spec["beard"] or "@@"]):
            for s in ch.material_slots:
                if s.material:
                    tint_hair_material(s.material, hc if "eyelash" not in nm else (0.02, 0.02, 0.02))
        if "low-poly" in nm:
            set_eye_color(ch, EYE_COLORS[spec["eye_color"]])
            _lift_texture(ch, gamma=0.7, gain=1.15, roughness=0.08)
        elif "teeth" in nm:
            _lift_texture(ch, gamma=0.7, gain=1.2, roughness=0.55)


def _lift_texture(ob, gamma, gain, roughness):
    """Lighter whites (eyes, teeth) and a sharper highlight; MAKESKIN materials are texture -> multiply -> BSDF."""
    for s in ob.material_slots:
        m = s.material
        if not m or not m.node_tree:
            continue
        nt = m.node_tree
        tex, mix = nt.nodes.get("diffuseTexture"), nt.nodes.get("diffuseIntensity")
        bsdf = next((n for n in nt.nodes if n.type == "BSDF_PRINCIPLED"), None)
        if not tex or not mix or not bsdf:
            continue
        mix.inputs["Color1"].default_value = (gain, gain, gain, 1)
        g = nt.nodes.new("ShaderNodeGamma")
        g.inputs["Gamma"].default_value = gamma
        nt.links.new(tex.outputs["Color"], g.inputs["Color"])
        nt.links.new(g.outputs["Color"], mix.inputs["Color2"])
        bsdf.inputs["Roughness"].default_value = roughness


_SKIN_AVG = {}


def skin_average(bm):
    """Mean colour of the skin's diffuse texture (for the flat look)."""
    mat = bm.material_slots[0].material
    imgs = [n.image for n in _walk_nodes(mat.node_tree) if n.type == "TEX_IMAGE" and n.image]
    img = next((i for i in imgs if "diffuse" in i.name.lower()), imgs[0] if imgs else None)
    if img is None:
        return (0.6, 0.45, 0.35)
    if img.name not in _SKIN_AVG:
        px = np.empty(len(img.pixels), np.float32)
        img.pixels.foreach_get(px)
        px = px.reshape(-1, 4)
        px = px[px[:, 3] > 0.5]
        # the atlas has black padding; drop it
        px = px[px[:, :3].sum(1) > 0.15]
        _SKIN_AVG[img.name] = tuple(np.median(px[:, :3], 0))
    return _SKIN_AVG[img.name]


def _walk_nodes(nt):
    for n in nt.nodes:
        yield n
        if n.type == "GROUP" and n.node_tree:
            yield from _walk_nodes(n.node_tree)


def toon_material(name, rgb, alpha_image=None, shade=0.6):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    nt = m.node_tree
    nt.nodes.clear()
    out = nt.nodes.new("ShaderNodeOutputMaterial")
    diff = nt.nodes.new("ShaderNodeBsdfDiffuse")
    s2r = nt.nodes.new("ShaderNodeShaderToRGB")
    bw = nt.nodes.new("ShaderNodeRGBToBW")
    ramp = nt.nodes.new("ShaderNodeValToRGB")
    ramp.color_ramp.interpolation = "CONSTANT"
    ramp.color_ramp.elements[0].position = 0.0
    ramp.color_ramp.elements[0].color = (shade, shade, shade, 1)
    ramp.color_ramp.elements[1].position = 0.3
    ramp.color_ramp.elements[1].color = (1, 1, 1, 1)
    mul = nt.nodes.new("ShaderNodeMix")
    mul.data_type = "RGBA"
    mul.blend_type = "MULTIPLY"
    mul.inputs["Factor"].default_value = 1.0
    mul.inputs[7].default_value = (*rgb, 1)
    em = nt.nodes.new("ShaderNodeEmission")
    L = nt.links.new
    L(diff.outputs[0], s2r.inputs[0]); L(s2r.outputs[0], bw.inputs[0]); L(bw.outputs[0], ramp.inputs[0])
    L(ramp.outputs[0], mul.inputs[6]); L(mul.outputs[2], em.inputs[0])
    if alpha_image is not None:
        tex = nt.nodes.new("ShaderNodeTexImage")
        tex.image = alpha_image
        tr = nt.nodes.new("ShaderNodeBsdfTransparent")
        mix = nt.nodes.new("ShaderNodeMixShader")
        L(tex.outputs["Alpha"], mix.inputs[0]); L(tr.outputs[0], mix.inputs[1]); L(em.outputs[0], mix.inputs[2])
        L(mix.outputs[0], out.inputs[0])
        m.surface_render_method = "DITHERED"
    else:
        L(em.outputs[0], out.inputs[0])
    return m


def _outline(ob, thickness=0.0018):
    """Inverted-hull outline: a flipped, back-face-culled shell one material slot further."""
    m = bpy.data.materials.get("flat_outline")
    if m is None:
        m = bpy.data.materials.new("flat_outline")
        m.use_nodes = True
        nt = m.node_tree
        nt.nodes.clear()
        em = nt.nodes.new("ShaderNodeEmission")
        em.inputs[0].default_value = (0.03, 0.025, 0.025, 1)
        out = nt.nodes.new("ShaderNodeOutputMaterial")
        nt.links.new(em.outputs[0], out.inputs[0])
        m.use_backface_culling = True
    ob.data.materials.append(m)
    sol = ob.modifiers.new("outline", "SOLIDIFY")
    sol.thickness = thickness
    sol.offset = 1.0
    sol.use_flip_normals = True
    sol.use_rim = False
    sol.material_offset = len(ob.data.materials) - 1


def apply_flat(bm, spec):
    skin = skin_average(bm)
    hc = HAIR_COLORS[spec["hair_color"]]
    flat_skin = toon_material("flat_skin", skin, shade=0.72)
    lips = toon_material("flat_lips", (skin[0] * 0.8, skin[1] * 0.45, skin[2] * 0.45), shade=0.72)
    bm.data.materials.clear()
    bm.data.materials.append(flat_skin)
    bm.data.materials.append(lips)
    g = bm.vertex_groups.get("lips")
    inlips = np.zeros(len(bm.data.vertices), bool)
    if g is not None:
        for v in bm.data.vertices:
            for e in v.groups:
                if e.group == g.index and e.weight > 0.5:
                    inlips[v.index] = True
    for p in bm.data.polygons:
        p.material_index = 1 if all(inlips[i] for i in p.vertices) else 0
    _outline(bm)
    for ch in children(bm):
        nm = ch.name.lower()
        if "low-poly" in nm:
            continue
        old = ch.material_slots[0].material if ch.material_slots else None
        img = old.node_tree.nodes.get("diffuseTexture").image if old and old.node_tree.nodes.get("diffuseTexture") else None
        if "teeth" in nm:
            m = toon_material("flat_teeth", (0.96, 0.95, 0.9))
        elif "tongue" in nm:
            m = toon_material("flat_tongue", (0.7, 0.25, 0.25))
        elif "eyelash" in nm:
            m = toon_material("flat_lash", (0.02, 0.02, 0.02), img)
        else:
            m = toon_material("flat_hair", tuple(max(0.03, x) for x in hc), img, shade=0.55)
        for s in ch.material_slots:
            s.material = m
        if spec["hair"] and spec["hair"] in nm:
            _outline(ch, 0.0012)


def clear_scene():
    for o in list(bpy.data.objects):
        if o.type in ("MESH", "ARMATURE", "EMPTY") and not o.get("keep"):
            bpy.data.objects.remove(o, do_unlink=True)
    bpy.data.orphans_purge(do_recursive=True)


def head_bounds(bm, body_only=False):
    obs = [bm] if body_only else [bm] + children(bm)
    pts = []
    dg = bpy.context.evaluated_depsgraph_get()
    for ob in obs:
        mw = ob.matrix_world
        ev = ob.evaluated_get(dg)
        me = ev.to_mesh()
        pts += [mw @ v.co for v in me.vertices]
        ev.to_mesh_clear()
    a = np.array([p[:] for p in pts])
    return a.min(0), a.max(0)
