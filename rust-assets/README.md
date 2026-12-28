# Reading Rexuiz data in Rust

`rexuiz-assets` reads the game data without depending on a renderer:

- virtual file system: Quake's PAKs, then the PK3s of a directory are
  mounted in alphabetical order, a later archive overriding an earlier one, and loose files in the
  directory come before the archives. A directory mounted afterwards
  (`~/.rexuiz/data`) overrides the previous one. Names are compared without
  regard to case, as in DarkPlacesRM;
- Quake 3 maps (IBSP 46): surfaces, meshes, Bézier patches (8 segments per
  section), entities, cluster visibility, light grid (64×64×128 spacing or
  the worldspawn's `gridsize` key);
- MD3 models (first frame), with the `<model>_0.skin` file if it exists.
  Entity items and weapons use the default models of `1vs1/qcsrc`
  (`items.rs`); the `sv_model_*` cvars are not read;
- Inter-Quake Models (`iqm.rs`, `INTERQUAKEMODEL` version 2),
  recognised by their header whatever their extension, as DarkPlacesRM
  does (the `newnex` DLC's `v_nex.md3` is one): each mesh a surface named
  after it for the skin files, float positions, texture coordinates and
  normals in the rest pose; skeletons and animations are not read yet;
- glTF 2.0 models (`gltf.rs`, `.gltf` with its files or `.glb`, the
  `gltf` crate, MIT or Apache-2.0), beyond DarkPlacesRM: read into the
  same skeletal model as ZYM, DPM and IQM (`SkeletalModel`), so they
  pose, animate, give tags and hold attached weapons. Every node of the
  scene is a joint (rigid: the scale, 39.37 units a metre, is baked into
  joint origins and vertices, as `tools/blender/gltf_to_iqm.py` does);
  skinned meshes follow up to 4 joints. glTF's +Y up and +Z forward
  become Quake's +Z up and +X forward. Animations are sampled at 30
  poses a second; those named as Rexuiz's player animations (`idle`,
  `run`, `die1`...) take `body.qc`'s numbers, else the file's order
  (`<model>.framegroups` still overrides). A player model (under
  `models/player/`, or with such names) stands with its feet at -24 and
  gets `bip01 r hand` and `bip01 l hand` weapon sockets under its hands,
  facing forward in `idle`. A material's name is its shader name; its
  base colour texture (times its factor) is used when no shader or
  image of that name overrides it. Not read: morph targets, cubic
  spline tangents (keys followed linearly), alpha modes, other maps, and
  a non-uniform or changing joint scale. Rexuiz's QuakeC refuses player
  model names other than `.zym`, `.dpm`, `.md3`, `.psk` and `.iqm`;
  `playermodel::path_allowed_with` adds glTF for the Rust server
  (`sv_rust_gltf_playermodels`), and a player model for every server is
  still converted to IQM;
- Quake 1 models (`mdl.rs`, `IDPO`), recognised by their first bytes
  since several `.mdl` files of the game are MD3s: first pose and first
  skin, as in DarkPlacesRM's `Mod_IDP0_Load` (seam vertices, the 162
  `m_bytenormals`). The texture is a shader or image named
  `<model>_0` if one exists, else the skin inside the file through
  `gfx/palette.lmp` or the built-in Quake palette. Rexuiz has no
  `gfx/colormap.lmp`, so no colour is fullbright;
- sky: six `<base>_rt … _dn` images from a shader's `skyparms`, else from
  the worldspawn's `sky` key under `env/`;
- collisions: solid world brushes and curved patch triangles
  (`collision.rs`), crossed by a box as in Quake 3's `CM_TraceThroughBrush`
  (1/32 unit epsilon). The contents mask picks the brushes:
  `CONTENTS_PLAYERCLIP` as well for a player. Items thus fall on curves
  too. The same module gives the contents of a point (liquids) and tests
  whether a box touches a trigger's brushes. `add_box` adds a box, for
  example a player with `CONTENTS_BODY`. Each patch triangle is 1/8 unit
  thick behind its face, so that point traces (shots, grenades, particles)
  stop on curved floors instead of going through. The hulls sit in a
  bounding-volume tree, built at the first trace, and a trace tests only
  the ones near its path: revdm1's 33,000 hulls cost 0.3 µs a trace
  instead of 34 µs. Boxes from `add_box` move, so they are always tested;
- skeletal player models (`skeletal.rs`): ZYM and DPM, recognised by their
  first bytes as in DarkPlacesRM (Rexuiz ships DPMs named `.zym`), with
  `<model>_0.skin` and the animations of `<model>.framegroups` ("first
  count fps loop"). Poses are interpolated between two frames; normals are
  recomputed for each pose. `attach` places a model in a bone, like
  `setattachment`;
- player colours (`colormap.rs`): `<image>_shirt` and `<image>_pants`
  layers added to the texture with the colours of
  `gfx/colormap_palette.lmp`, like `CL_SetEntityColormapColors`. The number
  holds the shirt in its high 4 bits and the pants in its low 4 bits
  (`_cl_color` 102 by default, `17 × (team − 1)` in teams). The colours are
  baked into the texture before lighting, while the engine adds them
  afterwards: only texels brighter than white differ;
- Q3 shader scripts: base image, sky, transparency, alpha test;
- TGA, PNG and JPG images, tried in DarkPlacesRM's order, with the alpha
  channel of a `<name>_alpha.jpg` file. A name without a directory (player
  skins) is looked for in `override/`, then `textures/`, then as is, like
  `imageformats_nopath`. Internal or external lightmaps
  (`maps/<map>/lm_NNNN`);
- sounds (`sound.rs`): PCM WAV and Ogg Vorbis as DarkPlacesRM; beyond
  it, Ogg Opus (`opus-pure`, BSD-3-Clause, at 48 kHz, surround and
  output gain included) and, with `symphonia` (MPL-2.0), FLAC (also in
  Ogg), MP3/MP2/MP1, AAC and ALAC (MP4/M4A, CAF), AIFF and every other
  WAV (24/32-bit, float, A-law, mu-law, ADPCM, extensible). Decoded whole
  or a packet at a time for music (`Stream`). Surround is mixed down to
  stereo (ITU-R BS.775 weights, LFE left out, scaled not to clip). Loop
  points: `LOOP_START`/`LOOPSTART`/`LOOPPOINT` tags in every tagged
  format (Vorbis comments, ID3 `TXXX`, APE, MP4), WAV `cue ` and `smpl`.
  A `.wav` name falls back to `.ogg`, then `sound::MORE_EXTENSIONS`.
  Limits: Symphonia's AAC decoder reads mono and stereo only (no 5.1
  AAC, no HE-AAC); Opus and AAC in MKV/WebM are not read;
- compressed textures (`compressed.rs`): DDS (DXT1/3/5, ATI1/2, the DX10
  header's BC1 to BC5 and BC7, uncompressed 24 and 32-bit) and KTX2 (the
  same BC formats and RGBA8, without supercompression), with their
  mipmaps. They are decoded to RGBA8 for every GPU, and BC1, BC2, BC3 and
  BC7 keep their blocks for a GPU that samples them (`Image::blocks`).
  With `r_texture_dds_load 1` (default 0, as DarkPlacesRM), `dds/<name>.dds`
  comes before the other files; `<name>.ktx2` and `<name>.dds` are tried
  after TGA, PNG and JPG. The BC decoder is `bcdec_rs` (MIT).
  `image::set_compression` (DarkPlaces' `gl_texturecompression`)
  compresses the TGA, PNG and JPG textures loaded next to BC1 (opaque) or
  BC3 (with alpha), with mipmaps, using `texpresso` (MIT): fast or high
  quality. The result is cached as DDS files named by the source file's
  hash, so a texture is compressed once. 2D pictures (`gfx/`), skies
  (`env/`) and lightmaps (`maps/`) stay as they are. For GPUs without BC
  (most phones) the target can be ETC2 instead (`etc.rs`, our encoder:
  the individual and differential colour modes and EAC alpha), cached as
  KTX2 files; KTX2 ETC2 files are read too, decoded with
  `texture2ddecoder` (MIT or Apache-2.0) where ETC2 is not supported.

`cargo run --release -p rexuiz-assets --bin rexuiz-check [DIRECTORY...]`
loads every map and reports missing textures, invalid surfaces, whether
there is a sky and the entity models loaded. Without arguments, it mounts
`~/Rexuiz/data`, then `~/.rexuiz/data`.
It also loads each `models/player/*.zym` model and its textures (details for
each with `REXUIZ_CHECK_VERBOSE=1`).
The exit code is 1 if a map fails to load.
