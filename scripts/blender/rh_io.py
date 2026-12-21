"""Rusty Hammer <-> Blender through files.

Run inside Blender (Text editor, `blender --python`, or a Blender MCP's code call):

    import sys; sys.path.append(r"<wfedit>/scripts/blender"); import rh_io
    objs = rh_io.import_region(r"...\\export_region-....obj")      # the export_region reply's path
    ...model...
    args = rh_io.export_model(r"...\\assist\\barn.obj")            # selected objects
    # args is import_model's arguments: file, lods, collision

The map is in inches (map units), Z up; the OBJ is written Y up about export_region's origin. Blender works in
metres, so the import scales by 0.0254 and the export by 1/0.0254.

Naming in Blender:
    UCX_<anything>     a convex collision piece (one object = one piece; keep each convex)
    <anything>_LOD<n>  level of detail n (1, 2, ...), written to a file of its own
    everything else    the model itself
"""

import os
import re

import bpy

INCH = 0.0254
AXES = dict(forward_axis='NEGATIVE_Z', up_axis='Y')
COLLISION = re.compile(r'^(ucx|col)_|_collision$|^collision$', re.I)
LOD = re.compile(r'_lod(\d+)$', re.I)


def import_region(path, collection='rh_region', lock=True):
    """Imports an export_region OBJ in metres with the map's axes. The objects go into `collection`; with
    `lock` they cannot be selected by a click, so the surroundings stay as they are while modelling."""
    before = set(bpy.data.objects)
    bpy.ops.wm.obj_import(filepath=path, global_scale=INCH, **AXES)
    new = [o for o in bpy.data.objects if o not in before]
    col = bpy.data.collections.get(collection) or bpy.data.collections.new(collection)
    if col.name not in bpy.context.scene.collection.children:
        bpy.context.scene.collection.children.link(col)
    for o in new:
        for c in list(o.users_collection):
            c.objects.unlink(o)
        col.objects.link(o)
        o.hide_select = lock and not o.name.startswith('sel_')
    return new


def _write(path, objs):
    bpy.ops.object.select_all(action='DESELECT')
    for o in objs:
        o.hide_select = False
        o.select_set(True)
    bpy.context.view_layer.objects.active = objs[0]
    bpy.ops.wm.obj_export(
        filepath=path,
        export_selected_objects=True,
        global_scale=1.0 / INCH,
        apply_modifiers=True,
        export_triangulated_mesh=True,
        export_materials=True,
        export_uv=True,
        export_normals=True,
        path_mode='ABSOLUTE',
        **AXES,
    )


def export_model(path, objects=None, lod_distance=600.0):
    """Writes the model for import_model: `objects` (default the selected meshes) with their UCX_ pieces into
    `path`, each LOD level into `<path>_lod<n>.obj`. Returns import_model's file, collision and lods."""
    objs = [o for o in (objects or bpy.context.selected_objects) if o.type == 'MESH']
    if not objs:
        raise ValueError('select the model (mesh objects) first')
    lods, main = {}, []
    for o in objs:
        m = LOD.search(o.name)
        if m and not COLLISION.search(o.name):
            lods.setdefault(int(m.group(1)), []).append(o)
        else:
            main.append(o)
    if not any(not COLLISION.search(o.name) for o in main):
        raise ValueError('only collision pieces are selected: select the model too')
    selected = list(bpy.context.selected_objects)
    active = bpy.context.view_layer.objects.active
    locked = {o: o.hide_select for o in objs}
    try:
        _write(path, main)
        stem = os.path.splitext(path)[0]
        out = []
        for n in sorted(lods):
            f = f'{stem}_lod{n}.obj'
            _write(f, lods[n])
            out.append({'file': f, 'distance': lod_distance * n})
    finally:
        bpy.ops.object.select_all(action='DESELECT')
        for o in selected:
            o.select_set(True)
        for o, lock in locked.items():
            o.hide_select = lock
        bpy.context.view_layer.objects.active = active
    args = {'file': path, 'lods': out}
    args['collision'] = 'objects' if any(COLLISION.search(o.name) for o in main) else 'auto'
    return args
