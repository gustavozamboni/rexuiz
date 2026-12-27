"""Convert a rigged glTF character and an animation library sharing its
skeleton into an IQM (version 2) player model for Rexuiz / DarkPlaces.

Run inside Blender, in the background:

    blender -b --factory-startup --python gltf_to_iqm.py -- \
        CHARACTER.gltf ANIMATIONS.glb OUT_DIR NAME

It writes OUT_DIR/models/player/NAME.iqm and the textures its meshes name
(OUT_DIR/models/player/NAME_<mesh>.png). Units: the model is scaled so
that it stands HEIGHT Quake units tall with its feet at z = FEET (the
player box of Rexuiz: -24 to 45), facing +X (Quake's forward).

Joints are rigid in IQM as DarkPlaces reads it (scales ignored), so the
scale is baked into joint origins and vertex positions, never into the
rotations.
"""

import bpy
import math
import os
import shutil
import struct
import sys
from mathutils import Matrix, Quaternion, Vector

HEIGHT = 69.0
FEET = -24.0

# Rexuiz's player animations, in the order body.qc numbers them when a
# model has no .animinfo: (name, action, loop, reversed, single last frame).
SCENES = [
    ("die1", "Death01", False, False, False),
    ("die2", "Death01", False, False, False),
    ("draw", "Pistol_Idle_Loop", False, False, False),
    ("duck", "Crouch_Idle_Loop", False, False, False),
    ("duckwalk", "Crouch_Fwd_Loop", True, False, False),
    ("duckjump", "Crouch_Idle_Loop", False, False, False),
    ("duckidle", "Crouch_Idle_Loop", True, False, False),
    ("idle", "Pistol_Idle_Loop", True, False, False),
    ("jump", "Jump_Loop", False, False, False),
    ("pain1", "Hit_Chest", False, False, False),
    ("pain2", "Hit_Head", False, False, False),
    ("shoot", "Pistol_Shoot", False, False, False),
    ("taunt", "Dance_Loop", True, False, False),
    ("run", "Jog_Fwd_Loop", True, False, False),
    ("runbackwards", "Jog_Fwd_Loop", True, True, False),
    ("strafeleft", "Jog_Fwd_Loop", True, False, False),
    ("straferight", "Jog_Fwd_Loop", True, False, False),
    ("dead1", "Death01", False, False, True),
    ("dead2", "Death01", False, False, True),
    ("forwardright", "Jog_Fwd_Loop", True, False, False),
    ("forwardleft", "Jog_Fwd_Loop", True, False, False),
    ("backright", "Jog_Fwd_Loop", True, True, False),
    ("backleft", "Jog_Fwd_Loop", True, True, False),
]

# Weapon sockets: joints added under the hands, named as the game looks
# them up. A weapon model points along its +X, and the game attaches it
# with no offset, so each socket is turned to face the body's forward with
# +Z up in the first frame of SOCKET_SCENE; it then follows the hand.
SOCKETS = {"hand_r": "bip01 r hand", "hand_l": "bip01 l hand"}
SOCKET_SCENE = "idle"


def render_preview(meshes, lo, hi, path):
    """A 128x176 front picture of the meshes as they stand."""
    scene = bpy.context.scene
    for o in bpy.data.objects:
        o.hide_render = o.type == "MESH" and o not in meshes
    camera = bpy.data.objects.new("preview", bpy.data.cameras.new("preview"))
    scene.collection.objects.link(camera)
    camera.data.type = "ORTHO"
    height = hi.z - lo.z
    camera.data.ortho_scale = height * 1.05
    # glTF characters face -Y in Blender: look at them from there.
    camera.location = ((lo.x + hi.x) / 2, lo.y - 5 * height, (lo.z + hi.z) / 2)
    camera.rotation_euler = (math.radians(90.0), 0.0, 0.0)
    scene.camera = camera
    scene.render.engine = "BLENDER_WORKBENCH"
    scene.display.shading.color_type = "TEXTURE"
    scene.display.shading.light = "STUDIO"
    scene.render.film_transparent = False
    scene.render.resolution_x, scene.render.resolution_y = 128, 176
    scene.render.image_settings.file_format = "PNG"
    scene.render.filepath = path
    bpy.ops.render.render(write_still=True)


def main():
    argv = sys.argv[sys.argv.index("--") + 1:]
    character, animations, out_dir, name = argv
    bpy.ops.wm.read_factory_settings(use_empty=True)

    bpy.ops.import_scene.gltf(filepath=character)
    arm = next(o for o in bpy.data.objects if o.type == "ARMATURE")
    meshes = [o for o in bpy.data.objects if o.type == "MESH" and o.parent == arm]
    before = set(bpy.data.objects)
    bpy.ops.import_scene.gltf(filepath=animations)
    # Keep the library's actions, drop its own mannequin and skeleton.
    for o in set(bpy.data.objects) - before:
        bpy.data.objects.remove(o, do_unlink=True)
    for o in list(bpy.data.objects):
        if o.type == "MESH" and o.parent is None:
            bpy.data.objects.remove(o, do_unlink=True)
    scene = bpy.context.scene
    fps = scene.render.fps / scene.render.fps_base

    bones = list(arm.data.bones)
    index = {b.name: i for i, b in enumerate(bones)}
    parents = [index[b.parent.name] if b.parent else -1 for b in bones]
    for i, p in enumerate(parents):
        assert p < i, "parents must come first"

    # Rest pose, for the scale.
    lo = Vector((1e9, 1e9, 1e9))
    hi = Vector((-1e9, -1e9, -1e9))
    for m in meshes:
        for v in m.data.vertices:
            p = m.matrix_world @ v.co
            lo = Vector(map(min, lo, p))
            hi = Vector(map(max, hi, p))
    scale = HEIGHT / (hi.z - lo.z)
    # glTF characters face -Y in Blender: a quarter turn makes it +X.
    turn = Matrix.Rotation(math.radians(90.0), 4, "Z")
    lift = FEET - lo.z * scale

    def place(p):
        q = turn @ (p * scale)
        return Vector((q.x, q.y, q.z + lift))

    def rigid(m):
        """A world matrix as (origin, rotation) in Quake space."""
        loc, rot, _ = (arm.matrix_world @ m).decompose()
        return place(loc), (turn.to_quaternion() @ rot).normalized()

    def local(world, parent_world):
        (o, r) = world
        if parent_world is None:
            return o, r
        (po, pr) = parent_world
        inv = pr.inverted()
        return inv @ (o - po), (inv @ r).normalized()

    # Joints: the rest pose relative to the parent.
    rest_world = [rigid(b.matrix_local) for b in bones]
    joints = [local(rest_world[i], rest_world[p] if p >= 0 else None) for i, p in enumerate(parents)]

    # Frames: each scene's poses, sampled at every frame of its action.
    arm.animation_data_create()
    frames = []
    anims = []
    for scene_name, action_name, loop, backwards, last_only in SCENES:
        action = bpy.data.actions[action_name]
        arm.animation_data.action = action
        if hasattr(arm.animation_data, "action_slot") and action.slots:
            arm.animation_data.action_slot = action.slots[0]
        start, end = (int(x) for x in action.frame_range)
        numbers = list(range(start, end + 1))
        if loop and len(numbers) > 1:
            numbers = numbers[:-1]  # the last repeats the first
        if backwards:
            numbers.reverse()
        if last_only:
            numbers = [end]
        first = len(frames)
        for f in numbers:
            scene.frame_set(f)
            world = [rigid(pb.matrix) for pb in arm.pose.bones]
            if scene_name == SOCKET_SCENE and f == numbers[0]:
                socket_world = world
            frames.append([local(world[i], world[p] if p >= 0 else None) for i, p in enumerate(parents)])
        anims.append((scene_name, first, len(numbers), fps, loop))
    scene.frame_set(0)
    arm.animation_data.action = None

    # The sockets: constant joints after the others.
    names = [b.name for b in bones]
    for hand, socket in SOCKETS.items():
        if hand not in index:
            continue
        rot = socket_world[index[hand]][1].inverted()
        names.append(socket)
        parents.append(index[hand])
        joints.append((Vector((0.0, 0.0, 0.0)), rot))
        for f in frames:
            f.append((Vector((0.0, 0.0, 0.0)), rot))

    # Meshes: unique (position, uv, normal) per corner, up to 4 joints.
    os.makedirs(os.path.join(out_dir, "models", "player"), exist_ok=True)
    texts = bytearray(b"\0")

    def text(s):
        at = len(texts)
        texts.extend(s.encode() + b"\0")
        return at

    positions, texcoords, normals, blend_index, blend_weight = [], [], [], [], []
    triangles = []
    mesh_records = []
    for m in meshes:
        mesh = m.data
        mesh.calc_loop_triangles()
        uv = mesh.uv_layers.active.data if mesh.uv_layers.active else None
        group_bone = {g.index: index.get(g.name) for g in m.vertex_groups}
        corners = {}
        first_vertex, first_triangle = len(positions), len(triangles)
        normal_matrix = (turn @ m.matrix_world).to_3x3()
        for tri in mesh.loop_triangles:
            ids = []
            for k in range(3):
                loop = tri.loops[k]
                v = tri.vertices[k]
                st = tuple(uv[loop].uv) if uv else (0.0, 0.0)
                n = tuple(mesh.corner_normals[loop].vector) if hasattr(mesh, "corner_normals") else tuple(mesh.loops[loop].normal)
                key = (v, round(st[0], 5), round(st[1], 5), tuple(round(c, 3) for c in n))
                if key not in corners:
                    corners[key] = len(positions)
                    positions.append(place(m.matrix_world @ mesh.vertices[v].co))
                    texcoords.append((st[0], 1.0 - st[1]))
                    normals.append((normal_matrix @ Vector(n)).normalized())
                    weights = sorted(
                        ((g.weight, group_bone.get(g.group)) for g in mesh.vertices[v].groups if group_bone.get(g.group) is not None and g.weight > 0),
                        reverse=True,
                    )[:4] or [(1.0, 0)]
                    total = sum(w for w, _ in weights)
                    bytes_ = [int(round(255 * w / total)) for w, _ in weights]
                    bytes_[0] += 255 - sum(bytes_)
                    blend_index.append([b for _, b in weights] + [0] * (4 - len(weights)))
                    blend_weight.append(bytes_ + [0] * (4 - len(weights)))
                ids.append(corners[key])
            # Blender's counter-clockwise front faces, written clockwise
            # as Quake's are.
            triangles.append((ids[0], ids[2], ids[1]))
        material = f"models/player/{name}_{m.name.lower()}"
        image = None
        if mesh.materials and mesh.materials[0] and mesh.materials[0].node_tree:
            for node in mesh.materials[0].node_tree.nodes:
                # The colour image: the one not feeding a normal map or a
                # roughness split (glTF's base colour may pass a mix node).
                targets = [l.to_node.type for out in node.outputs for l in out.links]
                if node.type == "TEX_IMAGE" and node.image and targets and not {"NORMAL_MAP", "SEPARATE_COLOR", "SEPARATE_RGB"} & set(targets) and image is None:
                    image = bpy.path.abspath(node.image.filepath, library=node.image.library)
        if image and os.path.exists(image):
            shutil.copy(image, os.path.join(out_dir, material + os.path.splitext(image)[1].lower()))
        else:
            print("no base colour image for", m.name)
        mesh_records.append((text(m.name.lower()), text(material), first_vertex, len(positions) - first_vertex, first_triangle, len(triangles) - first_triangle))

    joint_names = [text(n) for n in names]
    anim_names = [text(a[0]) for a in anims]

    # Pose channels: offset and scale for 16-bit values, a channel in the
    # mask only when it moves.
    channels = []
    for j in range(len(names)):
        values = [[o.x, o.y, o.z, r.x, r.y, r.z, r.w, 1.0, 1.0, 1.0] for (o, r) in (f[j] for f in frames)]
        offsets, scales, mask = [], [], 0
        for c in range(10):
            column = [v[c] for v in values]
            low, high = min(column), max(column)
            offsets.append(low)
            if high - low > 1e-6:
                mask |= 1 << c
                scales.append((high - low) / 65535.0)
            else:
                scales.append(0.0)
        channels.append((mask, offsets, scales))
    frame_data = []
    for f in frames:
        for j, (o, r) in enumerate(f):
            mask, offsets, scales = channels[j]
            value = [o.x, o.y, o.z, r.x, r.y, r.z, r.w, 1.0, 1.0, 1.0]
            for c in range(10):
                if mask & (1 << c):
                    frame_data.append(max(0, min(65535, int(round((value[c] - offsets[c]) / scales[c])))))
    num_channels = sum(bin(m).count("1") for m, _, _ in channels)

    # Bounds: the rest pose's, a fifth wider, for every frame.
    plo = Vector(map(min, *positions)) if positions else Vector()
    phi = Vector(map(max, *positions)) if positions else Vector()
    pad = (phi - plo) * 0.1
    plo, phi = plo - pad, phi + pad
    xy = max(math.hypot(x, y) for x in (plo.x, phi.x) for y in (plo.y, phi.y))
    radius = max(Vector((x, y, z)).length for x in (plo.x, phi.x) for y in (plo.y, phi.y) for z in (plo.z, phi.z))

    out = bytearray()

    def u32(*v):
        out.extend(struct.pack(f"<{len(v)}I", *[x & 0xFFFFFFFF for x in v]))

    def f32(*v):
        out.extend(struct.pack(f"<{len(v)}f", *v))

    header_size = 16 + 27 * 4
    ofs_text = header_size
    ofs_meshes = ofs_text + len(texts)
    ofs_arrays = ofs_meshes + 24 * len(mesh_records)
    n = len(positions)
    ofs_pos = ofs_arrays + 5 * 20
    ofs_tc = ofs_pos + 12 * n
    ofs_nrm = ofs_tc + 8 * n
    ofs_bi = ofs_nrm + 12 * n
    ofs_bw = ofs_bi + 4 * n
    ofs_tri = ofs_bw + 4 * n
    ofs_joints = ofs_tri + 12 * len(triangles)
    ofs_poses = ofs_joints + 48 * len(names)
    ofs_anims = ofs_poses + 88 * len(names)
    ofs_frames = ofs_anims + 20 * len(anims)
    ofs_bounds = ofs_frames + 2 * len(frame_data)
    size = ofs_bounds + 32 * len(frames)

    out.extend(b"INTERQUAKEMODEL\0")
    u32(2, size, 0, len(texts), ofs_text, len(mesh_records), ofs_meshes, 5, n, ofs_arrays, len(triangles), ofs_tri, 0,
        len(names), ofs_joints, len(names), ofs_poses, len(anims), ofs_anims, len(frames), num_channels, ofs_frames, ofs_bounds, 0, 0, 0, 0)
    out.extend(texts)
    for rec in mesh_records:
        u32(*rec)
    # position, texcoord, normal (floats), blend indexes and weights (bytes).
    for kind, fmt, comps, at in [(0, 7, 3, ofs_pos), (1, 7, 2, ofs_tc), (2, 7, 3, ofs_nrm), (4, 1, 4, ofs_bi), (5, 1, 4, ofs_bw)]:
        u32(kind, 0, fmt, comps, at)
    for p in positions:
        f32(*p)
    for t in texcoords:
        f32(*t)
    for v in normals:
        f32(*v)
    for b in blend_index:
        out.extend(bytes(b))
    for w in blend_weight:
        out.extend(bytes(w))
    for t in triangles:
        u32(*t)
    for i, (o, r) in enumerate(joints):
        u32(joint_names[i], parents[i])
        f32(o.x, o.y, o.z, r.x, r.y, r.z, r.w, 1.0, 1.0, 1.0)
    for j, (mask, offsets, scales) in enumerate(channels):
        u32(parents[j], mask)
        f32(*offsets)
        f32(*scales)
    for a, (scene_name, first, count, rate, loop) in enumerate(anims):
        u32(anim_names[a], first, count)
        f32(rate)
        u32(1 if loop else 0)
    out.extend(struct.pack(f"<{len(frame_data)}H", *frame_data))
    for _ in frames:
        f32(plo.x, plo.y, plo.z, phi.x, phi.y, phi.z, xy, radius)
    assert len(out) == size, (len(out), size)
    # The model selector's entry (models/player/NAME.txt: title,
    # picture, skin, model, species, description) and its picture, a
    # front view in the pose of the last frame sampled.
    with open(os.path.join(out_dir, "models", "player", name + ".txt"), "w") as f:
        f.write(f"{name.capitalize()}\nmodels/player/{name}\n0\nmodels/player/{name}.iqm\nspecies human\n\n"
                f"Converted from {os.path.basename(character)}\n")
    render_preview(meshes, lo, hi, os.path.join(out_dir, "models", "player", name + ".png"))
    path = os.path.join(out_dir, "models", "player", name + ".iqm")
    with open(path, "wb") as f:
        f.write(out)
    print(f"IQM {path}: {len(names)} joints, {n} vertices, {len(triangles)} triangles, {len(anims)} animations, {len(frames)} frames at {fps} fps, scale {scale:.2f}")


main()
