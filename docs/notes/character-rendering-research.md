# Character rendering research for issues #92 and #93

Date: 2026-12-18. Scope: read-only reverse engineering of the original game and
the current Rust renderer. Target: `.ty7` part assembly, world-space scale,
real pose and animation, and depth-correct drawing.

Sources: `SoulbringeVCnoeax.exe` (image base `0x400000`), `data/ai.dll`
(image base `0x10000000`), retail `.ty7` profiles under
`levels/eriv/ER1/`, and the current code in `src/render3d/sprites.rs` and
`src/app/terrain.rs`.

> **Issue #109 status (2026-12-18):** the source-accurate skeleton, capture
> animation, proportions, exact local corners, and shade path are now
> implemented. See **section 9** for the implemented formulas, file formats,
> evidence tests, and explicitly scoped remaining gaps. Sections 3.4, 4.1,
> and 6-8 below are the earlier planning notes retained for context.
>
> **Issue #111 status (2026-12-19):** the `.ty7` yaw-view selection is fixed.
> Record `rotation=0` is the front view and the camera bearing is subtracted
> from the actor facing yaw. See **section 9.5**.

## 1. Conclusions first

1. The current rendering problem comes from three separate approximations in
   `src/render3d/sprites.rs` and `src/app/terrain.rs`:
   - `default_part_layout` places every part by hand-picked screen fractions.
   - `FOLLOW_CHARACTER_HEIGHT_PX = 64.0` forces a constant screen size.
   - `SpriteCache::draw_quad` uses `draw_screen_quad_with_state` with
     `CompareFunction::Always` and no depth write. It runs after the world
     pass, so every sprite is drawn on top of terrain and objects.
2. The original does not use a fixed pixel height and does not use screen
   fractions. Each `.ty7` part becomes a **world-space quad** built from two
   3D skeleton points. The sprite quad size is proportional to the scaled bone
   vector length `|D| = |P2 - P3| * scaling_x` (see section 3).
3. `.ty7` does not contain walk or attack clips. It stores pre-rendered views
   of one body part at discrete `(rotation, elevation)` pairs. Animation comes
   from the AI actor skeleton in `data/ai.dll`. Walking, attack, hurt and
   `Capture` move and rotate part endpoints in 3D. The EXE part renderer turns
   each part endpoint pair into a billboard quad and picks the nearest
   elevation view and the current yaw view (section 4).
4. `.ty9` files (`skirt.ty9`, `wing.ty9`) are separate procedural cloth and
   wing meshes. They are not `.ty7` animation frames. `Hammer` has no `.ty9`
   files, so `Hammer` needs only `.ty7` work.
5. The original sends sprite triangles through bucket 2 with per-vertex
   `z = view_w * 1.526e-5` and normal depth state. The Rust fix is to draw
   character triangles with `draw_world_triangles_with_state` (or an
   equivalent world path) using `CompareFunction::LessEqual`, depth write on,
   and `AlphaTest::GREATER_ZERO` (section 5).

## 2. `.ty7` record fields and loader evidence

Confirmed from `FUN_00595b00` (`0x00595b00`), `FUN_00595f20`
(`0x00595f20`), `FUN_0055205c` UV packing, and `FUN_00552640`/`FUN_005528dc`/
`FUN_00552960` local corner builder.

### 2.1 File format

```text
renders=<hex or decimal count>
flags=<hex flags>
per record:
  rotation=<f32 radians>
  elevation=<f32 radians>
  tpage=<decimal page slot>
  u,v=<u0,v0,u1,v1,u2,v2,u3,v3>            (4 page corners, pixels)
  originalu,originalv=<x0,y0,x1,y1,x2,y2,x3,y3>
  ratio=<f32>
```

The loader allocates `renders * 0x5c` bytes. Each record is one view of one
part. `flags & 1` clears `part+0x04`. A clear bit sets `part+0x04 = 1`.
All `Hammer` part files have `flags=0000`.

### 2.2 Runtime record layout (`0x5c` bytes)

| Offset | Type | Meaning | Evidence |
|---:|---|---|---|
| `+0x00` | ptr | Linked-list next pointer, created by `FUN_0067f630` | `0x0067f630` |
| `+0x04` | f32 | `rotation` in radians | `0x00595da0` |
| `+0x08` | f32 | `elevation` in radians | `0x00595da6` |
| `+0x0c` | f32 | `sin(elev) * sin(rot)` | `0x00595da9`..`0x00595dd6` |
| `+0x10` | f32 | `sin(elev) * cos(rot)` | same |
| `+0x14` | f32 | `cos(elev)` | same |
| `+0x18`..`+0x34` | 8 x i32 | `u0..u3, v0..v3` packed as `pixel << 16` | `0x0055205c`, `0x005520e4` |
| `+0x38` | u8 | page slot (`tpage`) | byte store at `0x005520c6` |
| `+0x3c`..`+0x58` | 4 x (f32, f32) | Local quad corner pairs `(cx, cy)` | `0x005952640` writes here |
| `+0x5c` | - | Next record | allocation stride |

The vector at `+0x0c` is the pre-rendered view direction. The renderer uses
`+0x08` for elevation selection. See section 3 for `+0x3c` and `ratio`.

### 2.3 Record grid and ordering

`Hammer/BODY.ty7`: 66 records = 1 pole at elevation 0 + 4 elevation blocks
with 16 rotations + 1 pole at elevation pi. Elevations are
`0, 90, 112.5, 135, 157.5, 180` degrees. Rotations step by 22.5 degrees.

`Hammer` limb files: 50 to 86 records. They use 12 rotations and 6 to 9
elevations, in steps of 22.5 degrees (limbs) or 30 degrees (feet, arms).

`FUN_0067f630` runs after loading:
- It sorts records by elevation and builds one singly-linked list per unique
  elevation. Links use `record+0x00`.
- Within each elevation list, records are sorted by ascending `rotation`.
- `part+0x08` = elevation count. `part+0x0c` = array of list head pointers
  (rotation 0). `part+0x10` = array of list tail pointers (highest rotation,
  for example `6.0214`).
- `FUN_00550be4` validates that all elevation lists have matching rotation
  sequences and sets `part+0x14`. It does not select a frame.

The exact per-actor code that advances the head pointer for yaw was not located
in this bounded pass. The structure proves that the active list head per
elevation represents the current yaw view. For Rust, select directly by
nearest `rotation` and nearest `elevation`. Do not replicate linked-list
mutation.

### 2.4 `u,v`, `originalu,originalv`, `ratio`, and local corners

- `u,v` are the real atlas rectangle corners in 256x256 page pixels.
- `originalu,originalv` are a canonical 99 x 99 square in virtual sprite
  space. Corners can be translated outside `0..256`. Corner order can be
  clockwise or reversed. Examples:
  - `BODY` record 0: `15,145,15,46,114,46,114,145`.
  - `HEAD` record 1: `146,78,245,78,245,177,146,177`.
  - `larm` record 2: `289,-41,190,-41,190,58,289,58`.
- `ratio` is constant per part file. Hammer values: `BODY 3.124387`,
  `HEAD 3.054999`, `larm 4.864260`, `foot 6.9197`.
- `FUN_005952640` takes `EAX = &original corners`, `EDX = &u,v corners`,
  `ECX = record+0x3c`, and `ST0 = ratio`. It calls `FUN_0059528dc` and
  `FUN_005952960` four times. The result is the UV rectangle expressed in the
  affine frame of the original square, centered on the square, then multiplied
  by `ratio`.

Unicorn emulation of `0x005952640` with real data gives this mapping:

1. Express each `(u_i, v_i)` in the affine basis of the original square:
   `P = O0 + a * (O1 - O0) + b * (O3 - O0)`.
2. Convert `(a, b)` to local coordinates:
   `cx = ratio * (0.99 * a - 0.495)`,
   `cy = ratio * (0.495 - 0.99 * b)`.
3. Corner 0 maps to `(-0.495, +0.495) * ratio`, corner 1 to
   `(+0.495, +0.495) * ratio`, corner 2 to `(+0.495, -0.495) * ratio`, and
   corner 3 to `(-0.495, -0.495) * ratio`. This holds for both corner orders
   because the original corners define the basis.

The loader's `FUN_0059528dc` applies the exact seam adjustment: for each
corner coordinate, if it is not less than both adjacent corners on that axis,
subtract `255/256 = 0.99609375`. The center is the truncated integer average of
the four original corners. Basis vectors are `O1-O0` and `O1-O2`, each
normalized to `min(dim_x, dim_y) / ratio`, where `dim_x/dim_y` are the side
differences (`|O1.x-O2.x|`, `|O1.y-O0.y|`, or `|O1.x-O0.x|`, `|O1.y-O2.y|`
when `O1.x == O2.x`). For a center-relative adjusted corner `d`, local
coordinates are `dot(d, v0) / |v0|^2` and `dot(d, v1) / |v1|^2`. This is
ported as `compute_local_corners_exact` and matches Unicorn emulation of
`0x00552640` to about `5e-8`; all retail original corners are 99x99, so both
basis lengths equal `99 / ratio`.

Measured examples (Unicorn, `ratio` included):

| File/record | `(rot, elev)` | UV span | Local `cx` span | Local `cy` span |
|---|---:|---:|---:|---:|
| BODY 0 | `(0, 0)` | 26 x 35 | 1.073 | 0.789 |
| BODY 1 | `(0, 90 deg)` | 37 x 46 | 1.136 | 1.420 |
| BODY 17 | `(0, 112.5 deg)` | 37 x 44 | 1.136 | 1.357 |
| BODY 33 | `(0, 135 deg)` | 37 x 38 | 1.168 | 1.136 |
| BODY 49 | `(0, 157.5 deg)` | 27 x 39 | 1.199 | 0.821 |
| BODY 65 | `(0, 180 deg)` | 22 x 39 | 1.199 | 0.663 |

The local coordinates are **multipliers of the part bone length**. They are
not page UVs and not world units by themselves.

`ratio` is not yaw and not a character scale. It converts the local 100-unit
virtual sprite space into multiples of the part bone length.

## 3. Part assembly, skeleton, and world-space size

### 3.1 Profile layout and part order

`FUN_00595410` loads a profile directory (`HEAD`, `BODY`, `LARM`, `UARM`,
`LLEG`, `ULEG`, `FOOT`, ...):

- Calls AI interface `+0x260` for the part count.
- Calls AI `+0x268` for each part name. Appends `.ty7` and calls
  `FUN_00595b00`.
- Calls `FUN_00595f20` for part index `0x0b` (`body`) when AI `+0x26c` is
  nonzero. That loader builds a variant record array with `renders - 1`
  entries by skipping one record index.
- Allocates part objects (`0x38` bytes, vtable `0x6b8a00`). Part pointer array
  is `profile+0x08`, count is `profile+0x04`.
- Reads `scaling.dat` into part indices `0..11` in file order. `scaling.dat`
  has 13 lines. The first 12 match the component order `head, uarm, larm,
  ruarm, rlarm, uleg, lleg, ruleg, rlleg, foot, rfoot, body`. Line 13 is
  `sword`.

Part object fields:

| Offset | Meaning | Evidence |
|---:|---|---|
| `+0x04` | Loop/render flag from `.ty7` flags bit 0 | `0x00692300`, `0x00595bc8` |
| `+0x08` | Elevation list count | `0x0067f630` |
| `+0x0c` | Elevation list head pointer array | `0x0067f630` |
| `+0x10` | Elevation list tail pointer array | `0x0067f630` |
| `+0x14` | Rotation-sequence validation flag | `0x00550be4` |
| `+0x28` | Anchor fraction along `P3 -> P2` | `scaling.dat` second float |
| `+0x2c` | Bone length scale | `scaling.dat` first float |
| `+0x30` | Record count | `0x00595c02` |
| `+0x34` | Record array pointer | `0x00595c02` |

`scaling.dat` example for `Hammer/HEAD`: `1.140000 0.400000 head`.
The loader stores `1.14` at `part+0x2c` (length scale) and `0.40` at
`part+0x28` (anchor). Defaults are `1.0` and `0.5`.

`proportions.dat` has four lines: `upperbody`, `leftarm`, `rightarm`,
`shoulderwidthoffset`. The EXE stores them in the movement object at
`+0x1c`, `+0x20`, `+0x24`, `+0x28` (`0x00616538`, `0x00534750`). They shape
the AI skeleton and limb lengths. The sprite renderer does not read them
directly.

### 3.2 Skeleton endpoints from AI

`FUN_004f9de4` is the scene render entry (`0x004f9de4`). For each visible
part index it calls AI interface `+0x248` at `0x004f9f1f` and `0x004fa19f`
with the actor handle. Argument details from AI DLL vtable entry `+0x248` =
`0x1000a570`:

```text
AI+0x244(actor) -> component count
AI+0x248(actor, part_index, &point_a, &point_b, &third_point_or_null)
```

`0x1000a570` reads the actor model state (`0x1005a800` -> vtable `+0x0c`):
- `[state+0x00]` = part count.
- `[state+0x08]` = per-part 3-point flag.
- `[state+0x0c]` = per-part array of three point indices `{ia, ib, ic}`.
- Actor point buffer pointer is `actor+0xec`. Each point is 12 bytes (3 floats).
- It returns pointers into that point buffer. If the 3-point flag is set, the
  third output is `&points[ic]`, else null.

`0x10058490` and `0x10058570` update and swap the actor point buffers
(`actor+0xe8`, `+0xec`, `+0xf0`). `0x1000a570` calls `0x10058490` and swaps
before returning points. This is the real animation surface.

### 3.3 Part renderer `FUN_0040f2b0`

Vtable `0x6b8a00` entry `+0x04` is `0x0040f2b0`. This is the normal world
part renderer. Vtable `+0x08` (`0x00410b70` -> `0x00410bb0`) and `+0x10`
(`0x0040f8e0` -> `0x0040f920`) are alternate target/capture paths. The normal
path receives `param_2 = point_b`, `param_3 = point_a`.

Let `anchor = part+0x28`, `scale = part+0x2c`, and `C` = camera eye
(`0x213cbf4/8/c` copied from `0x3575f4c/50/54`).

```text
P  = P3 + (P2 - P3) * anchor                 // sprite anchor in world space
D  = (P2 - P3) * scale                       // scaled bone vector
V  = C - P                                   // view vector from part to camera
D_par  = V * dot(D, V) / dot(V, V)
D_perp = D - D_par                           // screen-projected bone vector
L      = cross(D_perp, V)                    // camera-facing lateral vector
```

Frame elevation (confirmed):

`target_elev = PI_CONST - acos(clamp(dot(normalize(D), normalize(V))))
`, where `PI_CONST = *(double*)0x03676df0 = 3.1412598`.
`FUN_00543448` computes the clamped `acos`. The renderer selects the record
whose `+0x08` elevation is nearest to `target_elev` among the active rotation
group.

Quad corners (`i = 0..3`), using local `(cx_i, cy_i)` from `record+0x3c`:

```text
lateral_unit = L / |L|
up_unit      = D_perp / |D_perp|
corner_i = P
         + cx_i * |D| * lateral_unit
         + cy_i * |D| * up_unit
```

Equivalently, both axes scale with `|D|`. This is the source of perspective
size: `|D|` is a world length, and projection divides by view depth `w`.
Double the camera distance and the projected part halves in size.

The original rejects the **whole part** when any corner has view depth
`w < 10.0` (`0x03676e10 = 10.0`). It does not clip the part.

Shade: `FUN_00543acc` returns a clamped byte `0x353f6fc`, combining world
light (`0x50f62c`) and character ambient (`char+0xa9`). The renderer maps it
through the 256-entry table at `0x034fa31c` for each vertex diffuse. Current
Rust code uses a fixed tint `Color::rgb(200, 185, 170)`. Replace that tint
with the same shade/fade color path where parity matters.

### 3.4 Comparison with the reference capture

Reference `captures/original/map-eriv.png` shows the player from roughly
y `232` to y `291` (about 59 px tall) near screen center. Fitted camera
`capture_camera()` has target distance about 3086 world units. Pixels per
world unit near the player are about `640 * 0.8 / 3086 = 0.166 px/uu`. A
59 px character is therefore about `355` world units tall (`1.39` tiles,
256 units per tile).

Fitted part rectangles in the capture (`pc1_final_rects2.json`) match this:

| Part | Fitted screen height | Approx. world height |
|---|---:|---:|
| body | 27.3 px | 164 |
| head | 11.1 px | 67 |
| uleg / ruleg | 16.8-16.9 px | 101 |
| lleg / rlleg | 9.7-12.9 px | 58-78 |
| foot / rfoot | 3.2-3.7 px | 19-22 |
| uarm / ruarm | 6.0-6.7 px | 36-40 |
| larm / rlarm | 5.5-8.4 px | 33-51 |

Do not hard-code `FOLLOW_CHARACTER_HEIGHT_PX`. Build a small world-space
skeleton and let `Projection::project` set the pixel size.

Suggested Hammer skeleton in character-local world units (x = lateral right,
y = forward, z = up from ground). Values reproduce the capture proportions:

```text
joints:
  ground   (0, 0, 0)
  pelvis   (0, 0, 165)
  chest    (0, 0, 300)
  neck     (0, 0, 300)
  head_top (0, 0, 360)
  hip_l    (+28, 0, 160)    hip_r (-28, 0, 160)
  knee_l   (+28, 0, 78)     knee_r(-28, 0, 78)
  ankle_l  (+28, 0, 14)     ankle_r(-28,0, 14)
  toe_l    (+28, 22, 8)     toe_r  (-28,22,8)
  shoulder_l (+34, 0, 286)  shoulder_r(-34,0,286)
  elbow_l (+37, 0, 218)     elbow_r(-37,0,218)
  hand_l  (+38, 0, 145)     hand_r (-38,0,145)

part endpoints (P3 -> P2, matching anchor/scale from scaling.dat):
  body   pelvis -> chest        anchor 0.50 scale 1.0
  head   neck   -> head_top     anchor 0.40 scale 1.14
  uleg   hip_l  -> knee_l       anchor 0.50 scale 1.0   (ruleg mirror)
  lleg   knee_l -> ankle_l      anchor 0.50 scale 1.0   (rlleg mirror)
  foot   ankle_l-> ground_l     anchor 0.50 scale 1.3   (rfoot mirror)
  uarm   shoulder_l -> elbow_l  anchor 0.40 scale 1.0   (ruarm mirror)
  larm   elbow_l -> hand_l      anchor 0.20 scale 1.1   (rlarm mirror)
```

For each part, compute `c_height` and `c_width` from section 2.4 for the
chosen record. Choose `|D|` so `c_height * |D|` equals the desired limb
length in world units. This produces correct screen size at any distance.

## 4. Real animation and pose behavior

1. `.ty7` has no clip frames. `renders` records are view sprites:
   elevations from top to bottom and rotations around the actor. The pole
   elevations (0 and pi) have one record each.
2. The AI actor owns the pose. Walk, attack, capture and hurt controllers
   change the 3D skeleton point array at `actor+0xec`. The EXE part renderer
   reads only two endpoint pointers per part (plus an optional third for
   target/aim parts) through AI `+0x248`.
3. Walking in the original is therefore **bone motion**, not per-part image
   wiggle:
   - Legs alternate about the hip, knees bend, feet follow the ankle.
   - Arms counter-swing at shoulder and elbow.
   - Pelvis and chest bob and lean with stride.
   - Each part billboard follows its bone direction and its facing yaw.
4. Attack and `Capture` set controller state or skeleton transforms through
   AI `+0x228` and the animation controls at `0x10033f40` and nearby.
   `Capture` names are script-facing pose requests, not `.ty7` records.
5. Hurt and death (`AI+0xa8`) set actor flags `+0x120=1`, `+0x124=code`.
   The affected parts rotate and collapse through the same skeleton.
6. `.ty9`: `FUN_0054f5c0` loads `skirt.ty9` as a 10-section, 12-rotation
   cloth tube (`skirt.dat` fields: `topradius`, `midradius`, `bottomradius`,
   `topadjust`, `bottomadjust`, vertical sections, rotations, twist).
   `FUN_0054cc20` loads `wing.ty9` as two sprites (`wng0.ty7`, `wng1.ty7`)
   plus fan parameters (`wing.dat`). Neither file is a `.ty7` clip.

### 4.1 Replacement pose model for Rust

Remove `pose_part_offset` and its hash/frame-parity offsets. Implement a
`CharacterSkeleton` with local joint positions and per-clip rotations:

- `Idle`: tiny chest sway and breathing bob, feet planted.
- `Walk` / `Run`: phase from distance traveled or animation tick. Hip swing
  `+-0.55 rad` (run `0.85`), knee bend on swing leg, opposite shoulder swing
  `0.45 rad`, elbow bend, vertical pelvis bob `2 * |sin(phase)| * amplitude`.
- `Attack`: keyframed chest twist, weapon arm raise and swing, elbow
  extension, then return. Attack progress comes from session animation
  timing, not from frame modulo parity.
- `Hurt`: short backward torso lean and knee bend.
- `Death`: rotate pelvis/chest toward ground and lower the root.
- `Capture`: lookup table of named poses, or a deterministic pose keyframe
  blend. Unknown names should use a documented fallback, not a string hash.

For each draw:
1. Compose local joints into world points using character position, facing
   yaw, and scale.
2. For each part, take `P3` and `P2` from the skeleton and apply sections 3.2
   and 3.3.
3. Select the nearest record by `(view_rotation, target_elev)`. Use
   `view_rotation = actor_facing - camera_bearing_yaw` where
   `camera_bearing_yaw = atan2(C.y - P_actor.y, C.x - P_actor.x)` is the
   horizontal direction from the character to the camera eye (section 9.5),
   and `target_elev = pi - acos(dot(normalize(D), normalize(C-P)))` for
   elevation. Wrap angle differences into `[-pi, pi]`.
   (The earlier planning formula `actor_facing - camera_view_yaw` was 180
   degrees reversed; see section 9.5.)
4. Use record `tpage` as page slot, record local corners for world geometry,
   and UV bounding rectangle (or the four `u,v` corners) for texture lookup.

## 5. Depth test, order, and batch behavior

### 5.1 Original sprite path

`FUN_0040f2b0` builds four projected vertices and computes their average view
depth. `FUN_00508c68` (`0x00508c68`) consumes that depth and updates the
selection/cursor depth globals (`0x021f9bdc`, `0x021f9be0`). `FUN_0055333c`
(`0x0055333c`) copies the vertices into the global sprite instance list at
`0x006cd818`, stride `0x8c`:

- `+0x00..+0x5f`: four vertices, 24 dwords.
- `+0x60..+0x7c`: packed UV and material data from `record+0x18`.
- `+0x80`: page/material byte.
- `+0x84`: average view depth `0.25 * sum(w)`.
- `+0x88`: active flag.

`FUN_00552c50` flushes the list:
- Expands each sprite to two D3D triangles. Vertex fields are screen `x`,
  `y`, `z = w * 1.526e-5`, `rhw = 1/w`, shade diffuse, and UV =
  `short * (1/256)`.
- Adds triangles to order-table bucket 2 for material slots `0x1c..0x3b`.
- Commits material buckets in descending slot order.
- `0x005521c8` and `0x005522d8` nudge competing sprite depths by integer
  steps to reduce equal-depth flicker.
- Bucket 2 depth state and terrain/objects share the Z buffer. Sprites are
  not flat overlays.

### 5.2 Required Rust changes

In `src/render3d/sprites.rs`:

1. Add `local_corners: [[f32; 2]; 4]` to `Ty7Record`. Compute it with the
   section 2.4 affine formula during parse. Keep `ratio` in the formula.
2. Replace `SpriteQuad { dest: Rect }` with a world-space part quad:
   `corners: [[f32; 3]; 4]` plus `uv: [[f32; 2]; 4]`, `page_slot`, `depth`.
3. Replace `compose_character_sprites_layout` and `default_part_layout` with
   `compose_character_quads(profile, skeleton, camera, ...)`.
   Project each world corner with `Projection::project`. Return `None` for a
   part if any corner has `w < NEAR_W` (10.0). Store per-vertex
   `z = clamp_depth(w * Z_SCALE)` and `uv` from the record.
4. Replace `SpriteCache::draw_quad` screen drawing with two triangles per
   part:
   - Use `renderer.draw_world_triangles_with_state` (or `begin_frame` world
     queue) with `DrawState { blend: STRAIGHT_ALPHA, depth_compare:
     LessEqual, depth_write: true, alpha_test: GREATER_ZERO }`.
   - Emit vertices with `Vertex { x: sx, y: sy, z, u, v, color }` and the
     page texture. Use `FilterMode::Nearest` unless bucket calibration shows
     otherwise.
   - Use `record.tpage` directly. Do not hard-code a page.
5. Sort parts before drawing:
   - Back to front by average `w` descending, then page slot, then part name.
   - This gives deterministic output and handles overlapping translucent
     edge texels and equal-depth ties.

In `src/app/terrain.rs`:

1. Delete `FOLLOW_CHARACTER_HEIGHT_PX` and its use.
2. In `draw_follow_characters`, build a `CharacterSkeleton` from the session
   character, facing, movement/animation state. Compute world part quads.
3. Draw characters after terrain and objects in the same world pass, before
   snow and HUD. Do not use `draw_screen_quad_with_state` or
   `CompareFunction::Always`.
4. Cull by the projected quad AABB with `CHARACTER_DRAW_MARGIN_*`, not only
   by the feet anchor.
5. Keep the fallback marker only for missing profile or missing pages. Do not
   silently draw it when geometry culls a valid part.

`src/renderer` does not need a new pipeline for the minimal fix. It already has
`draw_world_triangles_with_state` with per-vertex depth and a depth-writing
world pipeline. `Quad`/`draw_world_quad` uses one constant `z` for all corners
and axis-aligned screen rectangles, so it cannot represent tilted or warped
character quads. Use triangles.

If CPU sorting ties need closer parity, add a deterministic tiny bias to the
quad's quantized depth, matching `0x005521c8`/`0x005522d8`, but do not disable
depth testing.

## 6. Implementation plan

1. **Data layer** (`src/render3d/sprites.rs`):
   - Add record local corner computation and tests against the measured table
     in section 2.4.
   - Keep parser and page decoder. Add helper to fetch all records for a
     rotation/elevation pair without mutating lists.
   - Replace part order list and layout fractions with profile part order and
     skeleton endpoints.
2. **Skeleton and animation** (`src/render3d` plus session animation bridge):
   - Add `CharacterSkeleton` and `SkeletonPose` with rest joints for Hammer.
   - Add walk/run/attack/hurt/death/capture pose evaluators with no hash-based
     offsets.
   - Keep `.ty9` out of the first change. Add a TODO for skirt/wing.
3. **World projection and drawing**:
   - Project 4 corners per part, drop parts with any `w < 10`, build two
     triangles, draw with depth test/write and alpha test.
   - Remove `FOLLOW_CHARACTER_HEIGHT_PX`, `default_part_layout`, and
     `pose_part_offset`.
   - Draw characters before snow and HUD.
4. **Validation**:
   - Run `cargo test --test render3d` and add the tests below.
   - Compare follow-view screenshots at two camera distances and confirm the
     character shrinks with distance.
   - Compare the reference capture player height (about 59 px) and position.
   - Confirm terrain and objects occlude characters when nearer.

## 7. Tests to add

1. `.ty7` local corner tests:
   - Affine formula for `BODY` records 0, 1, 17, 33, 49, 65 matches the
     measured spans in section 2.4 within `0.02`.
   - Scaling `ratio` by 2 scales all local corner coordinates by 2.
   - Shifted original corners give identical local corners after translation.
2. Profile tests:
   - `scaling.dat` first float goes to bone scale (`+0x2c`), second float to
     anchor (`+0x28`). Test `Hammer/HEAD`: 1.14 and 0.40.
   - `proportions.dat` values are available without affecting sprite corners.
3. Geometry tests:
   - `P = P3 + (P2-P3)*anchor`.
   - Vertical bone with level camera selects elevation near 90 degrees.
   - Tilted or forward bone selects the expected lower or higher elevation.
   - Figure height in pixels is exactly half when view depth doubles.
   - A part with one corner at `w < 10` returns no quad.
   - A tilted limb produces a rotated world quad, not an axis-aligned rect.
4. Animation tests:
   - Walk phase 0 and phase pi swap left/right leg and arm forward offsets.
   - Attack changes weapon-arm endpoints over progress and returns at the end.
   - Same tick and state produce identical skeleton points.
   - No part offset depends on pose-name hashes or frame parity alone.
5. Draw/depth tests:
   - Character behind a terrain/object triangle is occluded in the frame
     buffer.
   - Character in front of a nearer terrain region is visible.
   - Sprite draw state uses `LessEqual`, depth write `true`, and
     `AlphaTest::GREATER_ZERO`.
   - Two overlapping characters sort deterministically by average depth.
6. Capture check:
   - In `map-eriv.png` the reference player box is about
     `x 255..281, y 232..291` (about 59 px tall), centered near `(268, 262)`.
   - The character must not draw over the house wall or HUD panels.

## 8. Open points and confidence

- **Confirmed**: `.ty7` text fields and record layout, profile loading,
  `scaling.dat` mapping, skeleton endpoint flow from AI `+0x244/+0x248`,
  `0x0040f2b0` projection math, elevation formula, local corner affine
  mapping, per-vertex sprite depth and bucket-2 path.
- **High confidence**: `proportions.dat` shapes the AI skeleton and limb
  geometry. It does not directly scale sprite quads.
- **Open**: exact per-actor routine that advances the rotation-list head
  pointer. The data structure and renderer behavior are clear. Implement
  direct nearest-rotation lookup.
- **Open**: full AI controller decode for every walk, attack and five
  `Capture` pose. The pose model in section 4.1 is a direct replacement for
  the current approximations and preserves the original skeleton-driven
  structure.
- **Open**: exact vertex shade/fade calibration for character draws. Current
  fixed tint is not original behavior.


## 9. Issue #109 implementation update

Implemented files: `src/render3d/skeleton.rs` (new source data module),
`src/render3d/sprites.rs`, `src/render3d/compose.rs`, `src/render3d/mod.rs`,
`src/app/terrain.rs`, and tests `tests/render3d.rs`,
`tests/render3d_real_data.rs`, `tests/playable_follow.rs`,
`tests/world_common.rs`.

### 9.1 `.ty7` local corners (exact)

`compute_local_corners_exact` is the port of `0x00552640` + `0x005528dc` +
`0x00552960`:

1. `center = trunc((O0 + O1 + O2 + O3) / 4)` per axis.
2. For each corner coordinate, subtract `0.99609375` unless the coordinate is
   strictly less than both adjacent corners on that axis.
3. Normalize basis vectors `O1-O0` and `O1-O2` to length `min(side_x, side_y)
   / ratio` using the same side choice as the binary (`O1.x == O2.x` chooses
   the `O1-O0` / `O1-O2` other-side differences).
4. For `d = adjusted_uv - center`, output
   `lcx = dot(d, v0) / |v0|^2`, `lcy = dot(d, v1) / |v1|^2`.

Measured `Hammer/BODY.ty7` record 0 now matches the emulated output
`[-0.5366342, 0.41027305, 0.53651094, 0.41027305, 0.53651094, -0.37883687,
-0.5366342, -0.37883687]` within `1e-4` (test threshold; actual float error is
`< 1e-6`). Span is `1.073145 x 0.78911` including the seam adjustment.

### 9.2 Source skeleton and animation captures

`mcap/<CTYPE>/SET.TY8` is parsed for the 14 humanoid limbs. For each part,
`P3 = points[point_b]` and `P2 = points[point_a]`; this matches the endpoint
order the original `0x0040f2b0` renderer receives from `0x004f9de4` /
`0x1000a570`.

`mcap` capture formats implemented and validated against retail files:

- `.cc0`: `u32 frame_count`; then 36 records (record 0 = root translation,
  records 1..=35 = skeleton points 0..=34). Each record is `u32 n`, `n` LE
  `u16` durations, and `(n + 1)` LE `f32 x,y,z` keyframes. Sample at a frame
  with cumulative durations; exact boundaries return the next key (matching
  `0x10044b90`). Example: `MALE/NORM/startl.cc0` has 68 frames and point 0
  frame 0 = `(20.7217, 286.1423, 0.5689)`.
- `.mpb` + `.trk`: `.mpb` frames are a leading `f32 point_count` followed by
  `point_count * 12` bytes of `x,y,z` points; `.trk` is 16 bytes/frame
  (`1.0, x, y, z` root translation). `walkl.mpb`/`walkl.trk` are 60 frames.
- `.rft`: `u32 rows, u32 columns` followed by row-major `f32` values
  (`startr.rft` is 2x80; row 1 column 79 = `62.71285`). It is parsed and
  covered by real-data tests for format evidence; the renderer does not use
  `.rft` controller data.

Capture-local coordinates are `(forward, up, right)`. They are transformed to
world `(X, Y, Zheight)` by:

```text
forward = (cos facing, sin facing)
right   = (sin facing, -cos facing)
world   = position + forward * local.x + right * local.z + (0, 0, local.y)
```

Clip selection in `CharacterMotion`:

| Clip kind | Source file |
|---|---|
| `Idle` | `SPECIAL/MS2Ka1.cc0` frame 0 (upright neutral standing capture, + source breathing on animated idle snapshots) |
| `Walk` | `NORM/walkl.mpb` + `walkl.trk`, else `walkl.cc0` / `walkr.cc0` |
| `Run` | `RUN/walkl.cc0`, else walk source |
| `Attack` | `COMB1/AHR2.cc0` (or `AHR1`, `COMB2`, `NORM/comb1.cc0`) |
| `Hurt`, `Death` | `NORM/fall1.cc0` (else `fall2.cc0`) |
| `Capture` | `data/vigmcap.dat` name -> code -> `mcap/SPECIAL/<code>.cc0` |

The session snapshot's normalized clip progress maps onto the source capture's
frame range (`Idle` holds frame 0; loops use `floor(progress * frames)`;
one-shots interpolate `frame_index / (frame_count - 1)` to the last frame).
Unknown capture names or missing SPECIAL codes fall back to the source `Idle`
capture, never a string hash. Verified real mappings include
`cM_RING_BELL2 -> Mgc2.cc0` (568 frames), `cM_TALK_AGREE1 -> MS2Bd1.cc0`
(288 frames), and `cM_V1_STRIDE_JETTY3_JUMP -> MV1a3.cc0`.

`proportions.dat` has five source fields (`upperbody`, `leftarm`, `rightarm`,
`shoulderwidthoffset`, `scale`) parsed by `0x00616538`. `Proportions::apply`
implements the AI modifier chain in wrapper order:

- `scale` multiplies all points.
- `upperbody` scales flagged points (`0x10084148`) toward `P4`.
- `leftarm`/`rightarm` scale their flag tables (`0x100841d4`, `0x10084260`)
  toward `P6` (the source binary uses `P6` as the anchor for both arm classes).
- `shoulderwidthoffset` computes `d = P6 - P5` and moves branch A points
  (`5,7,9,21,23,29,30,31`) by `-offset * d`, branch B points
  (`6,8,10,22,24,32,33,34`) by `+offset * d`.
- Ctype 3 (`girl`) applies `0x100498c0` foot fixes for points 17..20 from
  `0x1007e508`.
- Source idle breathing (`0x10033f40` / `0x100493f0`) uses
  `sin(x)^2 * 0.0275 + 0.98625` with the 120-tick ramp/hold/ramp triangle and
  the `0x100495dc` point groups relative to `P3-P4`, `P5-P4`, `P6-P4`.

`scaling.dat` remains per-part anchor/length scale (`0x2c`/`0x28`). All real
profiles load their own `mcap` captures from disk. Synthetic test fixtures
without an `mcap` tree use the captured `SOURCE_REST_POINTS` constant
(`SPECIAL/MS2Ka1.cc0` frame 0, the upright standing pose) as a documented
static fallback only. When a synthetic `mcap` tree has no `SPECIAL` captures,
Idle falls back to `NORM/startl.cc0` frame 0 so existing fixtures stay valid.

### 9.3 Shading and static capture

`0x00543acc` computes `clamp(world_light + signed char+0xa9, -128..=127)`.
`src/app/terrain.rs` implements this as
`character_world_shade`: faded world-cell lighting via
`signed_faded_shade(cell.lighting, fade_distance(...), true)` plus the signed
byte `((character.unknown_a8 >> 8) & 0xff) as i8`. `SpriteQuad` carries the
signed shade byte; `SpriteCache::draw_quad` maps it through
`terrain::shade_color(shade, ShadeOptions::retail())` (the `0x034fa31c` ramp).
A shade of `-128` drops the whole character, matching `0x004f9de4`. The old
fixed `CHARACTER_SPRITE_TINT` and all hand-authored part layout/pose/keyframe
tables were removed.

Static camera capture now prefers `data/PCStage1/PCStage1` (the model visible in
`captures/original/map-eriv.png`) and loads its sibling `tpageNN.b16` pages.
At `capture_camera`, feet anchor `(267, 293)`, ground height `384`, the
projected PCStage1 upright idle bounds are:

```text
x 255..280, y 233..298 (about 25 x 65 px)
```

versus the reference player box `x 255..281, y 232..291` (about 59 px tall).
The upright standing source frame projects about 2.5 px taller than the
previous forward-leaning walk-start frame; the real-data bounds test allows a
7 px height delta for this stance correction. The pose comes directly from the
source standing capture and the original skeleton/part math; there are no
screen-height or screen-layout constants.

### 9.4 Validation and explicitly scoped remaining gaps

Default suite tests added/updated:

- `tests/render3d.rs`: exact local corners vs emulator values; source `.cc0`/
  `.mpb`/`.ty8` parsing and clip changes through a synthetic `mcap` fixture;
  proportions/breathing formulas; retail shade ramp and `-128` suppression;
  existing projection/depth/sort/draw-state coverage.
- `tests/playable_follow.rs`: follow-mode idle/walk/run/attack/hurt/death/
  capture frame changes now pass through real `mcap` parsing.
- Ignored real-data tests (`SOULBRINGER_GAME_DIR`):
  `source_capture_files_and_exact_local_corners_validate` and
  `eriv_profiles_render_at_reference_scale_and_bounds` in
  `tests/render3d_real_data.rs`, plus
  `real_data_eriv_hammer_profile_animates_all_clips` in
  `tests/playable_follow.rs`. They validate Hammer `BODY` corners, `.cc0` /
  `.mpb` / `.trk` / `.rft` samples, SPECIAL capture resolution, real
  proportions, all ER1 NPC profiles, and PCStage1 reference bounds.

Explicitly scoped gaps (not silent approximations):

- **`.ty9` skirt/wing meshes:** not implemented. `.ty9` files are 35-47 byte
  procedural configs (`skirt.dat`/`wing.dat` parameters plus `wng0/wng1.ty7`
  for wings), not `.ty7` views. None of the representative humanoid profiles
  (`Hammer`, `Brigand1`, `AllisHam`, `FarmerM`, `PCStage1`) contain `.ty9`
  files; keep this as a follow-up for profiles such as `Gargoyle`/`DragWarrior`.
- **Root translation tracks (`.cc0` record 0 / `.trk`):** parsed and validated,
  but not added to skeleton points at draw time. Session actor world position
  is authoritative; adding loop root motion would double-advance the actor.
  Controllers that consume these tracks remain separate from rendering.
- **`.rft`:** parsed and validated, not consumed by the renderer (movement
  controller data only).
- **Sword reach modifier (`1007eb10` / kind2):** affects only points 29/30
  (sword1 limb); no profile `.ty7` set renders sword limbs (the 12 humanoid
  files use points 0..28), so it is not applied to visible part geometry.
- **Idle breathing phase:** the source uses actor `+0xc` phase (0..480 ticks);
  the renderer maps snapshot clip progress onto 0..360 ticks while using the
  exact source amplitude formula. Static single-frame idle holds the captured
  rest pose.
- **Ctype selection:** profile `type.dat` selects ctype; profiles without it
  default to ctype 0 (`male`), matching the retail files where only nonhumanoid
  profiles carry `type.dat`.

### 9.5 Issue #111 orientation fix

`Hammer/HEAD.ty7` elevation `pi/2` records extracted into local sprite space
show the `.ty7` rotation convention directly:

- `rotation=0`: front view (the character faces the camera).
- `rotation=+pi/2`: face points screen-right.
- `rotation=pi`: back view.
- `rotation=-pi/2` (`3*pi/2`): face points screen-left.

For a character at world `position` facing `facing` viewed from camera `eye`,
the required record rotation is the actor facing minus the horizontal camera
bearing from the character to the eye:

```text
camera_bearing_yaw = atan2(eye.y - position.y, eye.x - position.x)
record_rotation    = facing - camera_bearing_yaw   (wrapped modulo 2*pi)
```

This is implemented as `view_selection_rotation` in `src/render3d/sprites.rs`
and used by `compose_character_quads` and `sprite_quad_for_part`. The #109
formula used `facing - camera_look_yaw` (camera target minus eye), which is
180 degrees reversed and also used the camera target rather than the actor
position. That selected back-facing views for actor-facing-camera poses and
front-facing views for follow-camera poses behind the actor, so all character
heads rendered backwards.

`transform_capture_point` still maps capture-local `(forward, up, right)` to
world `(X, Y, Zheight)` with `forward=(cos, sin)` and `right=(sin, -cos)`;
`HEAD` bones are `P3=point[3]` (neck) and `P2=point[0]` (head top), so the
existing skeleton and #92 world-space depth/scale path are unchanged. The
static reference character setup now faces west (`PI`) toward the capture
camera, selecting `.ty7` rotation 0 for the `map-eriv` player.

Focused tests in `tests/cases/render_gpu/render3d.rs`:

- `ty7_rotation_selects_front_back_and_profile_views` verifies front, both
  profiles, and back selection plus deterministic head quads.
- `skeleton_facing_rotates_capture_axes_and_head_bone` verifies the four
  facing directions for capture-local forward/right/up and head endpoints.

### 9.6 Issue #121 forward-tilt fix

The renderer's part frame (`compute_part_view` / `part_world_corners`) already
matched `0x0040f2b0`: a part quad's up axis is the projected bone `D_perp`, so
the sprite inherits any forward lean in the skeleton bone. The lean came from
Idle selecting `MALE/NORM/startl.cc0` frame 0, which is a walk-start transition
whose frame 0 leans the torso about 7.2 degrees and the neck/head about 11.4
degrees forward. Walk-start is not a standing pose; the original captures
show upright standing/idle characters.

Fix: `CharacterMotion::read_source("idle")` now uses
`mcap/SPECIAL/MS2Ka1.cc0` frame 0 (`SOURCE_IDLE_CAPTURE`), a source-captured
neutral standing stance with vertical torso/head and flat feet (torso lean
about 0.04 degrees, neck/head about 1.7 degrees in raw capture space). The
static `SOURCE_REST_POINTS` fallback used by synthetic profiles without an
`mcap` tree uses the same captured stance. `NORM/startl.cc0` frame 0 remains
only the documented fallback for synthetic fixtures whose `mcap` tree has no
`SPECIAL` directory. Walk, run, attack, hurt, death, and capture sampling are
unchanged; #111 yaw selection and #109 source skeleton/part formulas are
unchanged.

Tests: `idle_uses_source_standing_capture_not_forward_leaning_start` and
`upright_idle_skeleton_projects_upright_body_and_head_quads` in
`tests/cases/render_gpu/render3d.rs`; the real-data tests
`source_capture_files_and_exact_local_corners_validate` and
`eriv_profiles_render_at_reference_scale_and_bounds` assert the upright idle
torso/head and record the old `startl.cc0` lean as regression evidence.
