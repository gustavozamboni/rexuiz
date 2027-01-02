# Rexuiz map viewer

`cargo run --release -p rexuiz-viewer -- [MAP | --play HOST:PORT] [--data DIRECTORY]... [--dlc DIRECTORY] [--rm] [--jump-grunt] [--footsteps] [--doublejump] [--walljump] [--dodging] [--no-vsync] [--no-culling] [--camera X Y Z YAW PITCH] [--no-window]`

## Releases and updates

`rust-viewer/release.sh` publishes the viewer as a GitHub release of
`gustavozamboni/rexuiz`, tagged `viewer-bN`. N is the commit count of the
release's commit, which must be pushed and have no uncommitted change.
The release holds:

- `rexuiz-viewer-linux-x86_64`, the Linux binary;
- `rexuiz-viewer.apk`, signed with this machine's `~/.android` key, the
  one installed APKs have (Android refuses an update signed otherwise);
- `rexuiz-viewer-version.txt`: `build N`, then each file's SHA-256.

`DRY_RUN=1 rust-viewer/release.sh` builds the files into
`target/viewer-release` and publishes nothing. Windows and macOS have no
release file yet.

A build made with `REXUIZ_BUILD=N` (the release script and
`rust-android/build-apk.sh` set it; the APK's `versionCode` is N too)
reads the version file of GitHub's newest release at launch
(`src/update.rs`). When its number is higher, the main menu offers
**Update**:

- the file is downloaded and must match its SHA-256;
- Linux: the new binary is renamed over the running one, which then starts
  again with the same arguments;
- Android: the APK goes to the system's package installer, which asks
  the player. The first time, Android asks to allow "Install unknown
  apps" for the viewer: the settings page opens, then press Update
  again.

A failed check, for example offline, is only logged. A failed update is
shown, and Update is offered again. A development build (no
`REXUIZ_BUILD`) never checks.

| cvar | default | |
| --- | --- | --- |
| `viewer_update_check` | 1 | 0: never ask for a newer release |
| `viewer_update_url` | `https://github.com/gustavozamboni/rexuiz/releases/latest/download/` | where the release's files are; trials point it at a local server |

## Voice messages on the keypad

The keypad's digits play the game's voice messages (`cmd voice NAME`).
Older binds get them on the keypad keys still free
(`viewer_binds_version 6`). Options › Controls can move each one.

| key | command | heard by |
| --- | --- | --- |
| 1 | `cmd voice taunt` | everyone (with the taunt animation; `sv_taunt`) |
| 2 | `cmd voice attack` | your team |
| 3 | `cmd voice attackinfive` | your team |
| 4 | `cmd voice meet` | your team |
| 5 | `cmd voice seenflag` | your team |
| 6 | `cmd voice needhelp` | your team |
| 7 | `cmd voice teamshoot` | the teammate who last shot you |

These are the names the game code accepts (`PLAYER_SOUND_VOICE_ALL`).
Rexuiz's own keypad sends team messages instead (`+userbind`). One of
them asks for `incoming`, which the server answers with "Invalid
voice". The server limits how often a voice plays
(`g_voice_flood_spv`). Each player model has its own voice.
`cl_voice_directional` and `cl_autotaunt` are in Options › Audio.

## Client name and country flags

At the last sign-on stage the viewer tells the server its name:
`cmd clientversion rexuiz-rs-bN-SYSTEM`, N being the build number and
SYSTEM `linux`, `windows`, `macos` or `android` (without `-bN` for a
build without a number, without `-SYSTEM` with `cl_share_os 0`;
`client_version` in `client.rs`). Rexuiz's
own client game does the same with `newrexuiz`, `rexuiz`, `nexuiz` or
`oldnexuiz`. The server logs the name ("Game client for PLAYER:
rexuiz-rs-b798") and keeps it in the `cv` score field. That field knows only
Rexuiz's names, so the scoreboard shows our players as U (unknown) for
now. Items lose their glow colour for a client it doesn't know
(`item_glow_customize`), as they did before the name was sent. A
letter of our own needs one of the two spare values of
`client-server/client.qh` upstream.

The scoreboard's `cv` column names each player's client in Rexuiz's
colours for its letters: Rexuiz+ (green, Rexuiz's R+), Rexuiz, Nexuiz+,
Nexuiz (red), Bot and ? (U). The game sends no version number for those
clients, only these kinds. A Rust viewer shows as Rust and its build
(`Rust b885`, orange) where a Rust server tells it (`rs_build`). The
column goes away when the server hides it (`sv_clientversion_hidden 1`).

A Rust server passes the systems it heard on to the Rust viewers
(`rs_os ENTITY:SYSTEM...`, `sv_client_os 1`), and an `os` column after
`cn` shows each one's icon (`osicons.rs`: a penguin, four tiles, an
apple, a robot's head, drawn by the viewer). The column is there only
when a player's system is known: on other servers, and for other
clients and bots, there is none. `cl_share_os 0` keeps your own system
to yourself.

With `sv_ip2country 1` the server sends each player's country, and a
`cn` column shows its flag between `cv` and the name. Spectators show it
too. The flags come from the server's `flagicons_v2` package, which is
downloaded like any other, or from the folder it names
(`sv_ip2country_subpath`). A missing or unknown flag shows `xx`. "17"
is animated, as in Rexuiz. Each flag picture is read the first time a
player shows it, not with the map.

## Surfaces that give off light

An image `<image>_glow` (or `<image>_luma`) beside a surface's own is added
to it, whatever the light there, as DarkPlacesRM does: lamps, screens,
weapons, a player's stripes, the pumpkin's face. Not done yet: `glowmod`
(the original tints the glow of some items) and `r_hdr_glowintensity`.

## Walls, doors and other brush models on a server

As in DarkPlacesRM, the map itself is only its world model: a wall, a door
or a pane (`*N`) is drawn and blocks only while the server sends an entity
that shows it, or the client QuakeC one (`func_clientwall`). So walls of
another game type (`gametypefilter`) or removed ones are not there. Unlike
the original, `func_illusionary` never blocks the prediction. In the
viewer's own game, without a server, entities not meant for a deathmatch
are left out.

## Names, flags and power-ups on players

- `cl_shownames` (1), as in the game: the name over the player you point
  at, with the health the server lets you know; 1 only your team in team
  games, 2 always, 0 never. `cl_shownames_cos` (0.99) is how near to the
  middle of the view.
- `viewer_name_flags` (0): 1 puts each player's country flag before that
  name, on any server that tells the countries (`sv_ip2country`).
- `viewer_player_flags` (1): their flag on their back, on a Rust server
  that wants it (`sv_player_flags`). It works with every player model
  that has the game's spine bones. 0 hides it.
- `viewer_powerup_glow` (1): strength glows blue and the shield purple, on
  a Rust server that wants it (`sv_powerup_glow`). Elsewhere players look
  as the game draws them.

## Downloads and installers

Each release (`viewer-bN` on GitHub) holds:

| System | Files |
|---|---|
| Windows 10 and later, x86_64 and Arm64 | `rexuiz-viewer-windows-ARCH-setup.exe` (installs for the current user, no administrator rights), or the bare `rexuiz-viewer-windows-ARCH.exe` (`ARCH`: `x86_64` or `aarch64`) |
| macOS 11 and later, Intel and Apple | `rexuiz-viewer-macos.dmg` (drag the app to Applications; signed ad hoc, so the first launch needs a right click then Open) |
| Linux x86_64 and aarch64 | `rexuiz-viewer-linux-ARCH.AppImage`, `rexuiz-viewer-linux-ARCH.deb`, or the bare binary `rexuiz-viewer-linux-ARCH` |
| Windows, macOS and Linux together | `rexuiz-viewer-standalone-without-installing.zip`: unzip and play, without installing or administrator rights |
| Android 8 and later | `rexuiz-viewer.apk` |

`release.sh` publishes the Linux x86_64 binary and the APK (signed with
this machine's key); the `Viewer packages` workflow then builds the
others on GitHub's machines (`rust-viewer/packaging`) and adds them,
with their lines in `rexuiz-viewer-version.txt`. The viewer updates
itself from its menu wherever it can replace its own file: the bare
binaries, the AppImage, the Windows installation and the macOS app; the
`.deb`'s viewer is updated by the package manager. Release builds on
Windows open no console window.

The standalone zip (`packaging/standalone.sh`) holds a folder per system
and a `README.txt`; a system whose build failed is left out. The game data
and the settings still go to the user's own folder. On Windows, Microsoft's
C runtime is built in, so nothing has to be installed beside the viewer.

The installer, the disk image, the AppImage, the zip and the `.deb` carry the
GPL's text and the licences of the libraries built in
(`packaging/licenses.py`). The bare binaries and the APK do not yet.

## Akimbo weapons

On a server, every weapon model the server puts in your view
(`viewmodelforclient`) is drawn where it says: akimbo's pair right and
left, and with the strength powerup's extra one
(`g_powerup_strength_akimbo`) a third in the centre. The viewer keeps
two more copies of each weapon for them (`EXTRA_HANDS`).

## Weapon colours

First-person weapons whose textures have colour masks (`<texture>_shirt`,
`<texture>_pants`, as the laser and the Super Shotgun) wear the colours
of the player in view, as in the game: the server's weapon entity gives
them (`colormap`), or your own `color` in single player. Without them
those parts would show black.

These textures and the players' are painted on a thread of their own
(`painter.rs`): a weapon or a player seen for the first time in new
colours keeps its former look for the few frames that takes, where
painting between two frames froze the picture for 10 to 110 ms.

## Map vote

At a match's end, when the server lets players choose the next map
(`g_maplist_votable`), the vote shows over the game (`map_vote.qc`):
the game type, the seconds left, then the maps in up to three columns,
each its picture and "N. name (votes)", your vote framed in yellow, and
"Don't care" below when the server offers it. A click on a map, or its
number key (1 to 9, 0 the tenth), votes with `impulse N`; the vote has
the mouse until the next map, and Tab shows the scores in its place.
The pictures are the game data's (`maps/NAME`); for a map the data lacks,
the server is asked once (`cmd mv_getpic SLOT`) and sends a small JPEG.
The game's own client also downloads the map's package for its picture;
the viewer does not, and shows the map's name instead until the server's
picture comes.

An impulse (a vote, a weapon) waits for a move whose time advanced a
millisecond: a predicting server drops a move as a repeat when its time
has not advanced half a millisecond (`moveframetime < 0.0005`), impulse
and all, which lost votes and weapon switches now and then.

## Function keys, zoom and screenshots

The function keys are bound as the game binds them (`rexuiz-extra.cfg`);
a settings file of older binds gets them where its keys are free
(`viewer_binds_version 4`):

| key | command | does |
| --- | --- | --- |
| F1, F2 | `vyes`, `vno` | `cmd vote yes`, `cmd vote no` |
| F3 | `spec` | `cmd spectate` |
| F4 | `ready` | `cmd ready` |
| F5 | `menu_showteamselect` | the team selection: the best team, the teams the server has (`_teams_available`), spectate |
| F6 | `team_auto` | `cmd selectteam auto; cmd join` |
| F7 | `quicksave` | `cmd quicksave` |
| F8 | `quickload` | load the last quick save (see [Saved games](#saved-games)) |
| F10 | `quit` | quit |
| F11 | `disconnect` | leave the game |
| F12 | `screenshot` | the next frame to `~/.rexuiz/data/screenshots/rexuizNNNN.jpg` (JPEG at 90, the first number free) |

As in the game (`Key_Event`), the function keys run their binds in the
menus, the console and the chat line too; only Controls, waiting for a
key to bind, takes them.

`cmd TEXT` sends TEXT to the server, as in the game. A bound command
the game does not run itself goes to the console, which forwards it to
the server.

The zoom is the client QuakeC's (`view_fov_calculate`): `+zoom` held, or
the Nex's secondary fire held when the server leaves the secondary to
the client (its init message's flag 16 clear) and
`cl_nex_secondary_zoom_disable` is 0, narrows the view; the server is
then told the zoom button too (`+button4`). `cl_zoomfactor` (5),
`cl_zoomspeed` (3.5, negative zooms at once) and `cl_zoomsensitivity`
(0: the aim slows by the zoom; 1: not at all) are the game's cvars; the
phone's and the Joy-Cons' aim slow like the mouse.

## Game settings

The game's cvars take their defaults from its own configs, read through
their `exec`s at start (`default.cfg`, `rexuiz.cfg`,
`rexuiz-extra.cfg`: about 4900), and for the client QuakeC's and the
engine's own from a built-in table (`cvars.rs`). Only the values the
player changes are saved, as `seta` lines of `rexuiz-viewer.cfg`; a value
set back to its default is dropped. The server's `sendcvar` requests are
answered from them (the weapon priority, `cl_autoswitch`, `cl_gunalign`,
`cl_gunalpha`, `cl_voice`, `voipvolume` and the others the game sends;
the voice's direction once `cl_voice` is on), except `_cl_id`, never
sent; a cvar the game does not define is answered without a value, as
DarkPlaces does. A change made in the menu during a game is
sent at once (`sentcvar`), as the game menu's "Apply immediately".

The crosshair is `view.qc`'s: `gfx/crosshair<crosshair>` (0: none; 1 to
6 are the engine's built-in pictures, 7 to 21 the game's) in
`crosshair_color_red/green/blue`, `crosshair_color_alpha` and
`crosshair_size` times its picture's size; with `crosshair_per_weapon`,
the weapon's own (`crosshair_<weapon>`, else `gfx/crosshair<weapon>`)
with its alpha and size factors and its colour unless
`crosshair_color_override`. Not ported yet: the hit flash and the hit
test's scaling and blur, the dot, and `cl_shownames`.

The Settings have these sections, besides Display, Graphics, Player and
Controls:

- **Game**: the zoom factor and speed (or instant), the slower aim when
  zoomed, the Nex secondary's zoom; the crosshair, picked among its
  pictures in its colour, its size, opacity and colour, per weapon or
  not. Per weapon, a weapon list edits each one's: its own picture or a
  numbered one, its size and opacity factors and, unless the common
  colour overrides it, its colour.
- **Player** also has the touch controls (below): shown or not, the aim's
  sensitivity, their scale, opacity and mirroring. Rexuiz's mouse
  acceleration slider is left out: its values, 0 to 0.1, do nothing in
  DarkPlacesRM (`m_accelerate` acts only below 0 or above 1); so is the
  UI mouse speed, the menus following the system's pointer.
- **Weapons** (the game's Weapon settings dialog): the priority list
  (Up and Down; the weapons it leaves out go last), the switch on
  pickup, the gun's opacity and alignment, the forced centre, the
  weapon spawn hints, the simple items (off, on, luma), the bright
  player skins and each weapon's model. The models, simple items and
  bright skins are the game's DLCs, loaded at the next join or map:
  `brightskins` first, then the weapon models, then for the simple
  items `chainsaw_v2`, `zapper_v2`, `supershotgun`, `powerups` and
  `simpleitems` or `simpleitems-luma` (`dlc.qc`'s order).

## Colour and frame rate

Graphics also has the game's Video settings that apply at once:

- `cl_maxfps` (the game's 125; "No limit" is 0): while playing, the
  frames wait for their time, which also saves a phone's battery.
- The colour controls, DarkPlacesRM's gamma ramp (`BuildGammaTable16`)
  after `r_glsl_saturation` (1): `v_contrastboost` (1), `v_gamma` (the
  game's 1.125), `v_contrast` (1) and `v_brightness` (0). DarkPlaces
  sets them as the display's gamma, for the whole screen at once; here
  the world's, the sky's and the HUD's shaders apply them as they draw,
  which costs no extra pass: exact on opaque surfaces, close on the
  translucent ones drawn over them. The menus are not affected.
- `r_ambient` (the game's 4): light added to every lit surface, in 64ths
  of full light, outside the overbright factor.

- `r_viewscale` (1), the resolution scale, 0.1 to 1: below 1 the world
  is drawn into a smaller texture (each side rounded up, at least 1/32
  of the window's, as DarkPlaces' `R_GetScaledViewSize`) and stretched
  over the frame with bilinear filtering; the HUD and the menus keep the
  full resolution. At 1 no texture is kept and the world is drawn
  straight into the frame.
- `gl_polyblend` (the game's 0.5, DarkPlaces' 1), the tint effect: DarkPlaces' `V_CalcViewBlend`
  over the 3D view, under the HUD, for the liquid at the eyes (water,
  slime, lava), the damage the server reports (`svc_damage`, a red flash
  fading 150/255 a second) and the powerups held (`STAT_ITEMS`: strength
  blue, speed yellow, invisibility grey, the Quake bits DarkPlaces tests).
  0 turns it off. Not ported: the bonus flash `bf` (no Rexuiz server
  sends it) and `v_cshift`.

- The effect limits, at the game's `default.cfg` values:
  `cl_particles_quality` (0.5) multiplies each effect's `count` and trail
  density (not its `countabsolute`), as DarkPlaces' `CL_ParticleEffect`;
  `cl_nogibs` (0; the menu's Lots, Many 0.5, Few 0.75, None 1) cuts each
  gib splash's amount by its share; `cl_gibs_maxcount` (100);
  `cl_casings` (1) and `cl_casings_maxcount` (30); `cl_decals_max` (192,
  at most 4096 drawn) and `cl_decals_time` (2 s, then a 1 s fade).
  `r_drawparticles_drawdistance` (2000) hides a particle farther than so
  many times its size. Not read: `r_drawdecals_drawdistance` (300 times
  a mark's size, past the maps' reach).

- Antialiasing, one choice as in the game's menu (off by default):
  `r_fxaa 1`, applied at once, smooths the 3D view's edges in the pass
  that copies it to the frame (the classic short FXAA, see
  `src/upscale.rs`; the world then goes to a texture even at full
  size); `vid_samples` 2 or 4 multisamples the world (resolved before
  the HUD), applied when the next map loads, and offered only when the
  GPU can multisample the frame's and the depth's formats and resolve
  them (any other count falls back to 1). The presets keep it.

- Motion blur `r_motionblur` and damage blur `r_damageblur` (0, off;
  0.5 recommended), applied at once: DarkPlaces' ghost texture, the last
  frame laid over the new one at an opacity that grows with the speed
  (400 to 800 units/s), the turning and the damage flash, at most 0.9
  (`src/motionblur.rs` has the formula and its constants). The speed is
  the view's own motion between frames. The world then goes to a
  texture even at full size; the HUD is not blurred.

- Gloss `r_shadow_gloss`, relief textures `r_glsl_offsetmapping` and
  water reflections `r_water` (all 0, off; off they cost nothing), by
  DarkPlacesRM's formulas. Gloss and relief need the map's `_norm` or
  `_bump` and `_gloss` images, and gloss a map with light directions.
  `r_water` mirrors the world in the one plane covering most of the view,
  at half the resolution (`src/mirror.rs`); refraction is not drawn.
- Each option explains itself and its cost when the mouse rests on it:
  `src/graphics_help.rs` holds the texts and how the costs were measured.
- Bloom `r_bloom` (0; the game's Ultra preset turns it on), applied at
  once: DarkPlaces' `R_Bloom_MakeTexture` at its defaults, which Rexuiz
  keeps (`src/bloom.rs`): the 3D view scaled down to 640 pixels wide,
  blurred along y then x over 4 texels with the "dot" weights, added over
  the frame less 0.125, under the HUD. As in DarkPlaces the glow adds
  about twice the image's brightness, so lit walls go nearly white.

Not ported yet from the Video tab: reflections (`r_water`), realtime
lights and shadows, and the other DarkPlaces renderer switches
(deluxe/offset/relief mapping, coronas, cel shading).

## Audio settings

Options has the game's Audio tab, heard at once:

- The volumes as the game's decibel sliders (−20 to 0 dB, the cvar being
  `10^(dB/10)`, a box muting it): `mastervolume` (1), `volume`, the
  effects (the game's 0.5, −3 dB), `snd_staticvolume`, the ambient
  sounds (1).
- `snd_perchannelvolumecontrol` (the game's 0, "deprecated"): DarkPlaces'
  per-channel volumes of the world's, the players' and the other
  entities' sounds (`snd_worldchannelNvolume`, `snd_playerchannelNvolume`,
  `snd_entchannelNvolume`, N 0 to 7), set by the game's seven groups
  (Info, Items, Pain, Player, Shots, Voice, Weapons; each slider sets
  every cvar of its group, `snd_csqcchannelN` included). Players are the
  view, the local map's other players and a server's entities 1 to
  `maxclients`.
- `snd_channels` (default 2), the speakers: 1 mono, 2 stereo, and real
  surround, one signal per speaker, as DarkPlacesRM: 4 (4.0), 6 (5.1),
  8 (7.1). Each speaker hears a sound by the angle between its direction
  and the sound's (`snd_speakerlayouts`: front speakers at ±45°, rear
  ones at ±135°, sides at ±90°, centre ahead; height lowers them all),
  so a rocket behind you comes from the rear speakers; the LFE channel
  stays silent, as in the engine. The engine's side-right speaker at
  180° is put at 270°. Stereo sounds and the music give the left
  speakers their left, the right ones their right, the centre their
  mean. The device is reopened with that many channels as soon as the
  menu changes it (the sound card must also be on its surround profile
  in the system's settings, or the system mixes it down); a device with
  fewer channels keeps fewer speakers. `snd_channellayout` (0) orders
  5.1 and 7.1 on the device: 0 the system's (ALSA order on Linux and the
  BSDs, the standard order elsewhere), 1 standard (FL FR C LFE RL RR SL
  SR: Windows, macOS, Android), 2 ALSA (FL FR RL RR C LFE SL SR). Back to
  stereo: `snd_channels 2`. 5.1 or 7.1 music files are still mixed down
  to stereo first.
- `snd_swapstereo` (every left speaker with its right one), and
  `snd_spatialization_control`, the headphone
  friendly mode: a sound's side is kept from 0.95 near (100 units) to
  0.7 far (10000 units), on a log scale (`snd_spatialization_min`,
  `_max`, `_min_radius`, `_max_radius`, `_power 0`).
- Sent to the server: `cl_voice_directional` (None 0, Taunts 2, All 1),
  `cl_voice_directional_taunt_attenuation` (Very short 3 to Very long
  1/64, Normal 0.5), `cl_autotaunt` (off 0, else its frequency; the
  menu's 0.65 when turned on), `cl_hitsound`.
- `con_chatsound` (1): the chat beep.

Not ported: the music volume `bgmvolume` (no music is played), voice
chat (`voipvolume`, the microphone), `snd_speed` (the output device's
rate is used) and channel layouts past stereo. `cl_sound_maptime_warning`
is in the game's menu but only the server plays the time warnings, and
Rexuiz's client never reads it.

## Menu languages

The menus come in English, Simplified Chinese, Spanish, French,
Portuguese, Russian, German, Japanese, Indonesian, Turkish, Korean,
Vietnamese, Italian and Dutch, chosen at the top of Options ›
Interface. The choice is saved as `prvm_language`, the cvar of Rexuiz's
language dialog. When the cvar is empty, the system's language is used
(`LC_ALL`, `LC_MESSAGES` or `LANG`), and English when it is not one of
these. The change takes effect at once.

Each language's texts are in `src/i18n/CODE.tsv`, one
`English<TAB>translation` line per text, built into the program. A text
missing from a table shows in English. To add a language, add a table
and a line to `LANGUAGES` in `src/i18n.rs`. The test
`every_table_reads_and_keeps_its_placeholders` checks that each `{}`
survives. The console, server messages and the game's own texts stay as
the server sends them.

Chinese, Japanese and Korean draw with a system font: Noto Sans CJK or
Droid Sans Fallback on Linux and Android, Microsoft YaHei, Yu Gothic or
Malgun Gothic on Windows, and PingFang, Hiragino or Apple SD Gothic Neo
on macOS. The program carries no CJK font, so it stays small. The font
loads only when one of these languages is chosen. Arabic, Hindi,
Bengali and Urdu, also among the most spoken, need letters joined or
reordered, which the menus' toolkit (egui) does not do yet, so they are
not offered.

## Music

The music follows DarkPlaces' CD emulation (`cd_shared.c`):
- **Menu:** the menus play `menu_cdtrack` while no game runs. In Rexuiz
  that is `music/rexuiz_intro.ogg`, from the `music_intro` DLC. When
  that DLC is not in a `dlcache`, it is downloaded once per run from
  `sv_dlc_repository`, as the game's menu does.
- **Games:** a game plays what its server asks for. That can be the
  map's track (`svc_cdtrack`; 0 means none), the intermission's
  (`sv_intermission_cdtrack`), or the radio's `cd` commands. A track
  number becomes a name through `cd remap $g_cdtracks_remaplist`. The
  name is looked for as DarkPlaces looks for it, in
  `sound/cdtracks/NAME.ogg` and the other usual places, then under the
  same names in the formats DarkPlaces does not read (Opus, FLAC, MP3,
  M4A, AAC, AIFF, CAF, MP2). Current
  Rexuiz maps rarely set a track, so a game is mostly silent, as in
  Rexuiz itself.
- **Volume:** the music plays at `bgmvolume` × `mastervolume`
  (Options › Audio › Music; Rexuiz sets 0.4), whatever the effects
  volume is. A `bgmvolume` of 0 pauses it.
- **Memory:** tracks are decoded as they play, so only their
  compressed bytes stay in memory.
- **Radio:** the server's radio (`client/radio.qc`) sends a track in a
  package with its address. The viewer downloads the package into
  `~/.rexuiz/data/dlcache` in the background and mounts it. It then
  plays the track from where the server is in it, looping or once, and
  drops a track whose file is still missing after 300 s. A muted music
  (`bgmvolume` 0) is raised to a tenth of the effects volume for it,
  as the game does.

Options › Audio holds the music settings:
- **Music:** `bgmvolume`.
- **Menu music:** `viewer_menu_music`, the viewer's own setting
  (default 1); 0 silences the menus' music at once.
- **Server radio:** `_radio` (default 1), the radio dialog's "Play next
  track". A track the server forces turns it back on.

The game menu shows the server's own items (`game_menu_read`), such as
Hints, Radio, an ability class, a nadget switch or the walkie-talkie.
Each button runs its commands. "Radio" (`cl_cmd showradio`) opens the
radio dialog: On (`cmd radiotoggle 1`), Off (`cd reset`) and "Play next
track". The console also takes `cd play|loop NAME [START]`, `cd stop`,
`cd reset`, `cd remap NAME...` and `cl_cmd COMMAND`.

## Interface settings

Options has the game's Interface tab, also in the in-game menu:

- DarkPlaces' info lines, bottom right, 12 units high on a half-black
  strip: `showfps` (0; 1 frames per second, measured each second, "spf"
  in red below 1; 2 milliseconds per frame), `showtime` and `showdate`
  (0; local time in `showtime_format` "%H:%M:%S" and `showdate_format`
  "%Y-%m-%d").
- Rexuiz's speedometer `cl_showspeed` (0): the horizontal speed
  (`cl_showspeed_z 1` the whole speed) in `cl_showspeed_unit` (0 bare
  units, 1 qu/s, 2 m/s, 3 km/h, 4 mph, 5 knots; a unit is an inch),
  `cl_showspeed_size` 30 high at `cl_showspeed_position` 0.7.
- Its accelerometer `cl_showacceleration` (0): a bar from the centre,
  green speeding up and red slowing down, `atan(a × 0.0004 ×
  cl_showacceleration_scale) / π × 400` wide (scale 5; `_size` 40,
  `_alpha` 0.5, `_position` 0.6, `_z` 0). Hidden while spectating. The
  acceleration is measured between two speeds the server sends, and
  dropped after 0.1 s without a change.
- Its pressed keys `cl_showpressedkeys` (1: while spectating someone, 2:
  always, 0 never), from the server's `STAT_PRESSED_KEYS`, at
  `cl_showpressedkeys_position` "0.5 0.8".
- The waypoint sprites of the game's HUD & Waypoints dialog
  (`client/marker.qc`): the markers the server sends (flags and their
  carriers, bases, keys, control points, help and danger pings, race
  checkpoints...) drawn at their place, or on the screen's edge with
  their arrow turned towards it when out of view; each team sees its own
  picture (or text), animated sprites run at 2 frames a second, and
  health or building bars show under them. They fade with time, beyond
  their range, near the edges (`g_waypointsprite_edgefade*`) and the
  crosshair (`_crosshairfade*`) and with distance (`_distancefade*`).
  Settings: `cl_hidewaypoints` (0 all, 1 team waypoints only, 2 none),
  `g_waypointsprite_scale` (1) and `g_waypointsprite_alpha` (1). A
  moving marker stands where it was last sent (no smoothing).
- The status bar's panel backgrounds (`sbar_position`): a
  `gfx/hud/sb_ammobg` an eighth taller behind the armour and health
  (`sbar_armor_background`, `sbar_health_background` 1: in team games;
  `sbar_ammo_background`, `sbar_timer_background` 0: none; 2 always), in
  your team's colour times `sbar_color_bg_team` (0.5), else in
  `sbar_color_bg_r`, `_g`, `_b` (0 0.25 0.17, also the scoreboard's), at
  `sbar_alpha_bg` (0.8). `viewsize` (100) over 100 drops them, 120 or
  more the whole status bar but the crosshair.
- The team radar (`client/radar.qc`): the map's overview picture
  (`gfx/MAP_radar`, else `gfx/MAP_mini`; no radar without one) in a
  corner, with your arrow in white, the players the server sends (your
  team mates) in their team's colour, the waypoint sprites' icons, pings
  and Onslaught's links. `cl_teamradar` (1 in team games, 2 always, 0
  never), `cl_teamradar_position` ("1 0", top right, kept clear of the
  HUD unless its third number says 1 or 2), `cl_teamradar_size`
  ("128 128"), `cl_teamradar_rotation` (0 turns with the view, 1 to 4
  west, south, east or north up), `cl_teamradar_zoommode` (0 near and
  the whole map while zooming, 1 the reverse, 2 always near, 3 always the
  whole map), `cl_teamradar_scale` (4096 units across),
  `cl_teamradar_background_alpha` (0 takes 0.4, below 0 none) and
  `_foreground_alpha` (0.8). It hides with the scoreboard. The `radar`
  command (`m`, a new default bind, and `ons_map`) toggles the big one:
  the whole map in the middle, north up, in its team-coloured frame. Not
  ported: `v_flipped`, the LMS spheres and links' colour gradient (half
  of each colour).
- `sbar_showbinds` (1): how a message's `{command}` reads: 0 the action,
  1 its first key, 2 both ("action (KEY)", or "(not bound)").
- Added: DarkPlaces' chat and notify lines, `con_chat` (Rexuiz's 5) for
  `con_chattime` (30 s) and `con_notify` (4) for `con_notifytime` (3 s);
  0 lines hides them.

The speedometer, accelerometer and keys hide with the scoreboard. Not
ported: the menu skins, the language choice, `cl_font_iceland` (big
prints use the game font) and `cl_showpressedkeys_old`.

## Network settings

Options has the game's Network tab, also in the in-game menu; the
settings apply from the next join:

- `shownetgraph` (0): DarkPlaces' two graphs of the game connection's
  last 4 seconds of packets, incoming and outgoing, above the bottom
  right corner, with the bytes of the last second. Each packet is a
  column (DarkPlaces draws lines) 1500 bytes high: orange unreliable,
  white reliable, green acknowledgements, a red column a lost packet, a
  yellow mark one over the rate. Packets count 28 bytes more for their
  UDP and IP headers. The blue rate-limit line and a hosting server's
  graphs are not drawn.
- `_cl_rate`, the network speed (Low 8000, Medium 24000, High 64000,
  Unlimited 128000 bytes a second): the game's `rate 128000`, else
  DarkPlaces' 40000, at least 1000.
- `cl_netfps`, input packets a second (the game's 125; 1 to 1000), and
  the value told to a server's `sendcvar`.
- `cl_curl_maxdownloads` (5) downloads at a time, and `cl_curl_maxspeed`
  (10000 KiB/s; 0 none) for all of them together, a server's slower
  `--maxspeed=` winning, for the server's DLC and map packages.
- `cl_port` (0, any): the local UDP port; when taken, any port is used.

## Advanced settings

Options and the in-game menu end with the game's Advanced tab's
settings list: every cvar the game's configs set (about 5000, with
their descriptions from `seta NAME VALUE "DESCRIPTION"`), the client
QuakeC's own defaults, and the engine settings the viewer follows that
the configs leave out (`showfps`, `con_notify`, `snd_swapstereo`...,
with DarkPlaces' descriptions). The filter keeps the settings whose
name or description holds every word typed. A value is set on Enter or
when its field is left, and saved; a changed one shows in yellow, and
Default forgets it. Settings the viewer does not use are kept and saved
but change nothing, and some apply at the next join or launch.

The tab's other choices are left out: the Discord status (no Discord
integration) and `sv_threaded` (the viewer runs no server thread of its own).

## Demos

DarkPlaces' demos: a game on a server kept as the messages the server
sent (`.dem`: the CD track line "-1", then each message's length, view
angles and bytes), to watch again.

- The main menu's Demos tab lists the `.dem` files under `demos/` and
  `autodemos/` of the user directory (`~/.rexuiz/data`) and the game
  data folders, with a filter, Play and Timedemo, and the game's "Record
  demos while playing" (`cl_autodemo`, 0).
- `cl_autodemo 1` records each level of each server joined to
  `cl_autodemo_nameformat` (the game's `demos/%Y-%m-%d_%H-%M`, local
  time) followed by `_MAP.dem`, a new file at each map change, as
  `CL_ParseServerInfo` does.
- Console: `record NAME` before joining records the next join (to
  `demos/NAME.dem`, across its map changes; "Client demo recording must
  be started before connecting"), `stop` ends it, `playdemo NAME` and
  `timedemo NAME` play one (`demos/` added to a bare name).
- Playback reads the messages as the clock passes the last server time
  (`CL_ReadDemoMessage`), turns the view with the recorded angles, and
  sends nothing; prediction is off. A timedemo reads one message a
  frame, without the `cl_maxfps` cap, and ends with DarkPlaces' report
  ("N frames S seconds F fps").
- Without a window, `--playdemo FILE` and `--timedemo FILE` play a demo
  through and print what it showed (a check, not a benchmark);
  `--slowmo SPEED` plays it at that speed and `--rewind SECONDS` jumps
  that far ahead as it starts.
- `--screenshots SECONDS[,SECONDS...]` takes one after that many seconds of
  play (`~/.rexuiz/data/screenshots`), for pictures without a key press.
- Controls, as DarkPlaces has them: `pausedemo` stops and starts the
  clock (`cls.demopaused`), `slowmo SPEED` sets the playback speed (1 as
  recorded; kept for the next demos), `rewind SECONDS` jumps ahead
  (the messages read without waiting until the clock passes the target)
  or back (the demo read again from its start up to the target,
  `CL_RewindDemo_f`). The game menu (Esc) shows them while a demo plays:
  back 30 and 10 s, pause, ahead 10 and 30 s, and the speeds ×0.25 to ×4.
- The demo player ("Enable demo player" in the Demos tab,
  `menu_demo_hud`, off by default; `menu/demo.qc`): a bar with the
  demo's name to drag by its title and the game's buttons
  (`gfx/demo_*`): previous demo, 30 s back, pause and play, 30 s ahead,
  next demo, stop. It has the mouse, Esc stops the demo, and a demo's
  end plays the next one in `demos/` (`demo_track`). Its video
  recording button (`cl_capturevideo`) is not ported.

Not ported: `cl_autodemo_delete`, and the `csprogs.dat` DarkPlaces adds
to its demos (the viewer uses none; DarkPlaces plays these with the
game's own).

## Live mode for map makers

A map opened on its own (`rexuiz-viewer MAP`, or a map from the menu,
not a server's) is watched: when the file it came from changes, its
loose `maps/MAP.bsp` or the package holding it, the viewer loads it
again where the camera is, flying. Compile with q3map2 (or
`tools/maps/build.sh`) into a game folder the viewer reads (`--data
DIR`) and the change shows within a second of the compiler's end. A
file is taken once it has stayed the same for 0.4 s, so a compiler
still writing it is waited for. Nothing to set; servers' maps are not
watched.

Realtime mode: open the map's source itself, `rexuiz-viewer
path/to/maps/NAME.map` (its game folder, above `maps`, is mounted; a
`.map` elsewhere has its own folder mounted), and every save in
NetRadiant or a script shows within a second, with no compile:
brushes, curved patches, entities and their models, textures and their
alignment (`rexuiz_assets::mapfile`). Without the compiler there is no
visibility and no `misc_model` in the world, and the lighting is
approximate (`rexuiz_assets::lightbake`): lightmaps are baked at load
from the map's own lights, close to q3map2's defaults. These are the
`light` entities (`light`, `_color`, linear with `spawnflags 1`), the
`q3map_surfacelight` surfaces, the sky shader's `q3map_sun`, and the
worldspawn's `_ambient`, `_minlight` and `_lightmapscale`, all with
shadows. There are no bounces, no light grid for models and no spot
cones. A map with none of these keeps a plain sun and ambient. Boca
Chica bakes in about 3 seconds on 12 threads. After that, each save bakes
only the faces it changed (and those a moved light reaches) in well
under a second; moving an entity bakes nothing. When geometry changed,
the shadows of the faces kept may be out of date, so a full bake runs
in the background and the map loads again once it is done. A save that does not read (half
written, a typing error) prints why and leaves the map as it was.

The map editor works in realtime mode while you fly (F switches walking
and flying). Aim at an entity (a spawn, an item, a weapon, a light, a
car...) and click or press Enter to select it: a yellow box shows it and
a card at the bottom left says what it is, where and its angle. Then:

| Key | Does |
|---|---|
| G | carry it with the view (on an 8-unit grid); G or a click puts it down |
| R, T | turn it 15 degrees left, right (a brush a quarter turn) |
| Arrows | move it 8 units along the view's nearest axis, or sideways |
| Page Up, Page Down | move it 8 units up, down |
| Insert | copy it, 64 units along x, and select the copy |
| Delete | delete it |
| Backspace | undo, 50 steps |
| N | open or close the panel (the mouse is free while it is open) |
| Ctrl+S | save the changes into the `.map` |
| V | follow the file's changes with the view, or not |
| B | a new 64-unit box brush where the crosshair is |
| Wheel, keypad + and − | push the selected brush's aimed side out or in, 8 units |

The panel adds an entity where the crosshair meets the world: pick a
spawn, weapon, item, light or car from its groups and it is placed
standing on the floor (or just off the wall) on the grid, then
selected. Below, the selection's keys can be edited, removed or added
(`spawnflags`, `target`, `light`, `team`...); Apply writes them.

The card also lists the selection's keys (its entity's, for a brush),
the first twelve; N opens the panel to edit them all. A crosshair shows
where you aim. What a click would select is outlined
thin and white beforehand, with its class beside the crosshair.

Changes stay in memory until you save, with Ctrl+S or the panel's Save
button; until then the card says there are unsaved changes. Undo goes
back through them all. Only what changed is rewritten: the keys and
points changed, the rest of the file as written, comments included.
After each change the map is built again from the editor's text, in
place: no loading screen, and the camera, the selection and undo stay.
The old game's sounds, pictures and GPU textures are reused, and only
the lighting of the faces that changed is baked again, so on Boca
Chica a change shows in about 0.3 seconds. A change saved from
NetRadiant, a script or an AI still loads at once, and shows what
changed: added or changed brushes and entities outlined in green, what
went in red (blinking, then fading over five seconds); the view flies
to them (V turns that off, or on again; not while walking, nor for a
change larger than 4096 units, like a map written again whole); and a
line at the top left says what it was, the last six kept for fifteen
seconds ("+3 brushes · light changed"). Brushes are compared by their
text, so a moved brush is one removed and one added. If the file changes on disk while the
editor has unsaved changes, those changes are kept, and saving writes
over the file. Brushes are selected the same way:
their edges show in yellow and the side aimed at in cyan, the card
gives their entity (`worldspawn`, `func_door`...), size, lowest corner
and that side's texture, and the panel edits their entity's keys. G,
the arrows, Page Up and Page Down move them, R and T give them a
quarter turn about the middle of their box (textures turning with
them; turning back gives them as they were), Insert copies one into the
same entity, Delete deletes it (with its entity when it was that
entity's only brush), and the wheel resizes it by its cyan side. A new
box takes the texture of the last side picked or given. With a brush
selected, the panel shows its cyan side's texture and every texture of
the game's files and the map's folder as thumbnails, with a filter: a
click gives it to the cyan side, or to every side with "Every side". Textures stay in place
on a moved or resized brush (texture lock), patches are not edited, and anything
else (cutting, free rotation, vertex editing) is still NetRadiant's: the
view follows its saves.

## Hosting a game

The main menu's Create tab is the game's Multiplayer › Create
(`tab_multiplayer_create.qc`). The game hosts with a listen server in
its own engine; the viewer has none, so Start runs Rexuiz's dedicated
server from the install the game data comes from and joins it.

- The tab: the game type (`_gametype`, the 22 of the game's menu); its
  maps, as the menu lists them from their `.mapinfo` (generated from the
  map's entities when missing, as `map_info_generate` does; hidden,
  forbidden and, unless `g_maplist_allow_frustrating`, frustrating maps
  left out), each with a box for the rotation (`g_maplist`, All and
  None); and the match settings: Server mode (`menu_public`: single
  player, private or public), PIN code (`sv_pin_code`), server name
  (`hostname`; empty for "NAME's Rexuiz server",
  `menu_use_default_hostname`), time limit (`g_timelimit`), the type's
  score limit (`g_scorelimit`, `g_ctf_scorelimit`...), player slots
  (`menu_maxplayers`, 8), humans and bots at least (`menu_minplayers`),
  extra bots (`bot_number`), bot skill (`skill`), teams (`g_tdm_teams`,
  `g_dom_teams`, `g_kh_teams`), RocketMinsta (`rm`) and the UDP port
  (`port`, 26000; the next free one when busy). Press Start, or
  double-click a map for its Map information (`dialog_mapinfo.qc`): its
  picture (`maps/NAME`, `levelshots/NAME`, `gfx/NAME_mini`, else
  `gfx/m_nomap`), title, author, features ("Full item placement" with
  `has weapons`, else "MinstaGib only"), the game types it supports, its
  description, and Play.
- Mutators (`dialog_mutators.qc`): the profiles `g_profile` enables, at
  most 4, among the game's `NAME_profile` cvars (`minsta`, `duel`,
  `overkill`...; the game reads `NAME_CVAR` over each cvar). Old mutators
  (`dialog_oldmutators.qc`): footsteps, gravity (in percent of 800),
  runes, hook, jet pack, pinata, pickups, weapons stay, ammunition,
  MinstaGib, akimbo, the start weapons (`g_start_weapon_*`) and start ammo
  (`g_start_ammo_*`). Both are written to the server's config with the
  tab's other cvars; the viewer keeps them in its settings file, where the
  game's `set` cvars last until it quits.
- The server (`viewer_server`, Advanced): `auto`, the default, or
  `rust` hosts on the Rust server
  ([`rust-server`](../rust-server/README.md)) in a thread of the viewer,
  saved games included; `rexuiz` uses Rexuiz's programs. The Rust server
  needs only the game data, so phones and installs without Rexuiz's programs host too. When
  it does not start, Rexuiz's server takes over if there is one.
- Rexuiz's server: `linux-bins/<processor>/rexuiz-dedicated` (its
  executable bit set when missing, as the game's script does), or
  `rexuiz-dedicated*.exe` on Windows, in the folder above the game data;
  `viewer_server_binary` (Advanced) names another. It gets `-basedir` and
  `-userdir` (the same folders, maps and downloaded packs as the
  viewer's).
- Either executes `viewer-server.cfg`, written in the user's `data/` at
  each start: the player's game cvars, then the tab's, then `nextmap` (a
  dedicated server starts through its `_init` map, `startmap_dm`, and
  takes `nextmap` after it). Single player also binds it to 127.0.0.1.
- The viewer joins once the server prints "--- Game started ---" (90 s
  at most), and stops it (`quit`, then a kill) when you leave the game,
  as a listen server ends with its player.
- `--host MAP` hosts MAP with the saved settings and joins it, as the
  Create tab does: `cargo run --release -p rexuiz-viewer -- --host
  bocachica`. Without a window it prints what it saw, as `--play`.

Phones have no Rexuiz server: the Rust server hosts there.

### Campaign

The Singleplayer tab's Campaign is the game's
(`tab_singleplayer_campaign.qc`, levels from `menu-server/campaign.qc`):
Classic Campaign (`rexclassic`), Survival Campaign (`rexsurvival`), Arena
Training (`rexuiz`) and Single Player (Demo) (`spdemo`), chosen with
`g_campaign_name`. It lists the levels won (✔), the level reached and
the next one ("???"); only those reached start. Difficulty is
`menu_campaign_skill` (Easiest -1 to Insane 3, default Medium 1).

A level starts on the dedicated server as the Create tab's games do,
in single player mode, with `g_campaign 1`, `_campaign_name`,
`_campaign_index`, `_gametype`, `g_campaign_skill` and
`g_campaignNAME_index`; the server's campaign code sets its bots, skill,
limit and settings, goes on to the next level after a win and saves the
progress to `campaign.cfg` in its data folder (`~/.rexuiz/data`, the
file Rexuiz itself keeps), which the tab reads. The maps of the
campaigns other than Arena Training come from the game's DLC packs,
which the server and the viewer load. Without a window,
`--campaign NAME:LEVEL` (LEVEL from 1) starts a level as `--host` does.

Winning a campaign's last level makes its server code save
`g_campaignNAME_won 1` and run `menu_cmd campaign_won`, a command of
the game's menu that a server alone cannot reach. While a campaign is
hosted, the viewer looks at `campaign.cfg` every two seconds. When the
file is written again with that flag, it opens the game menu with the
winner dialog (`dialog_winner.qc`: `gfx/winner` and "You have
successfully completed the Single Player Campaign!"), whose OK opens the
credits. Replaying an earlier level of a won campaign leaves the file
as it is, so the dialog shows only for the last level.

The main menu's Credits button shows `rexuiz-credits.txt` from the game
data (`dialog_credits.qc`): titles (`**`), roles (`*`) and names
centred, scrolling a line a second until a wheel or a click takes over.
The Rust client's own credits come first. The menu music's attribution
(`music_intro_credits.txt`, CC-BY) comes last.

### Saved games

Rexuiz saves single player games with DarkPlaces' `save` and `load`,
in 14 slots of the player's `data/` folder, `slot1.sav` to
`slot14.sav`: 1 to 10 the player's, 11 and 13 the autosaves, 12 and 14
the quick saves (F7 `quicksave`, the server's game code saving in turn
into each). A slot's line is the `_slot_descriptionN` cvar of the
player's `config.cfg` ("MAP - DATE"), the files and cvars Rexuiz's own
Load Game dialog reads.

- The Rust server saves and loads in DarkPlaces' format: its saves load
  in Rexuiz and Rexuiz's load in it. A game only this computer joins
  (Singleplayer, campaigns, a Create tab game on "This computer only", a
  load) can save. With `viewer_server rexuiz`, such a game runs on the
  game's own program with `-dedicated` (`linux-bins/<arch>/rexuiz-sdl` on
  Linux; on Windows and macOS the install's `rexuiz-sdl` names are
  tried), since Rexuiz's dedicated server is built without `save` and
  `load` (`CONFIG_SV`). A campaign level without bots gets one player
  slot, as in Rexuiz, so its saves load back the same way.
- Loading runs `exec viewer-server.cfg`, `set _restore_game 1` and
  `load slotN` with `maxplayers 1`, as the dialog's
  `set _restore_game 1; maxplayers 1; load slotN`. The config first
  mounts with `curl --pak` the downloaded DLC packs (`dlcache/`) the
  saved game used: the map's, and for each model or sound of its
  precache lists the game folders lack, the first `zzz-rexdlc_*.pk3`
  holding it. Packs that only replace a model the game has stay out.
- The Singleplayer tab's folded Load game section lists the slots; a
  double click or Load loads one. In a game this computer hosts, the game
  menu's Save or load game section also saves into slots 1 to 10. Console
  commands: `quickload` (the last quick save, `_slot_quick_secondary`),
  `load slotN` and `save slotN`.
- Rexuiz's server code autosaves only for a player whose `netaddress`
  is `local`, the engine's loopback player in the same program as its
  server. A player who joins over the network, as the viewer does, gets
  no autosaves; quick saves (F7) work.
- The game's server code runs `saveconfig` after each save. On a server
  sharing the player's folder, that writes the server's cvars over the
  player's `config.cfg`, binds included. While the viewer hosts, it checks
  the file twice a second and when the server stops, and puts the player's
  file back with only the `_slot_*` lines the server wrote.
- Not ported: Rexuiz's fallback when a load fails (`loadfallback`:
  starting the save's campaign level again with its spawn parameters).

## Touch controls

On a phone the game shows DarkPlacesRM's touch controls
(`vid_touchscreen.c`, on in its mobile builds), laid out by the game's
`dptouchscreen.cfg`, with a player's `dptouchscreen_custom.cfg` over it
when present: a move pad and an aim pad, fire, secondary fire, jump,
crouch, next weapon, reload, hook, use and drop buttons on both sides,
the menu button and the button that turns them off and back on. A
finger belongs to the area it went down in until it lifts. The move pad
walks by the finger's distance from where it went down (`cl_forwardspeed`
400 and `cl_sidespeed` 350 at a thirty-second of the screen, added after
`+speed`); the aim pad turns by its motion, `cl_pitchspeed` 150 and
`cl_yawspeed` 140 degrees a thirty-second of the screen times
`vid_touchscreen_sensitivity` (0.25), slowed by the zoom like the other
aims. `vid_touchscreen_scale` (1) sizes the game's areas,
`vid_touchscreen_mirror` (0) swaps their sides,
`vid_touchscreen_overlayalpha` (0.5) is their icons' opacity, and
`vid_touchscreen 0` hides them (the default off a phone; read when a map
starts or a server is joined). Not ported: the layout editor, the
screen keyboard button and the voice chat button.

## Menus

A server's map packages (`curl --pak --forthismap --as NAME --for
FILES URL`, DarkPlaces' autodownload) are kept from its commands until
the next `curl --clear_autodownload`; after the sign-on, a package
whose files are all there is skipped, one in a `dlcache` is mounted,
and the others are downloaded over http(s) into
`~/.rexuiz/data/dlcache` (each once, 1 GiB at most, checked to hold
its `--for` files) and mounted, before the map loads. `udp:/` packages
come over the game connection, one at a time, as DarkPlaces does:
`download NAME`, then `cl_downloadbegin` and `sv_startdownload`, the
blocks acknowledged in the input packets (`clc_ackdownloaddata`), and
`cl_downloadfinished`, whose size and CRC must match; the file goes to
the `dlcache` too. A refusal (`stopdownload`) or 15 s without data
skips the package. Rexuiz's servers refuse archives by default; the Rust
server sends its map's packs to the viewer
([`rust-server`](../rust-server/README.md), Rust clients). As in `Cbuf_Execute`, `//` begins a comment only
at a line's start or after a space, so `http://` addresses stay whole.

The window's icon is the Rexuiz logo (`assets/rexuiz_icon.png`, the
launcher's `rexuiz_icon.png`), built into the binary; Wayland takes
icons from desktop files instead. Alt+Enter switches borderless
fullscreen on and off, in menus and games; `--fullscreen` starts in it.
(F11 is the game's `disconnect`.)
The main menu's header shows the logo, then three tabs and Quit:
**Multiplayer** (the first) joins an address and lists the public
servers, asked for as the menu opens (Refresh asks again), filtered by
name or map, in columns that fit (long names are cut short, whole on
hover; a server answering over IPv4 and IPv6 is listed twice, tagged
`IPv4` and `IPv6`); **Singleplayer** lists the data's maps, a click
plays one; **Options** holds the settings sections (Display, Graphics,
Player, Game, Weapons, Controls). The game menu (Esc) is this menu
too.

When no map is found in the game directories, Multiplayer and
Singleplayer show a
Game data section: **Download the game data** fetches the 12 base
packages (`data/*.pk3`, 430 MB; not `data20091001.pk3`) into
`~/Rexuiz/data` (`src/gamedata.rs`), as the Rexuiz launcher does: the
first of its mirrors (`MIRRORS`) that answers gives `index.lst`
(`MD5|SIZE|PATH` lines) and `index.lst.sig`, an RSA-4096 PKCS#1 v1.5
SHA-256 signature checked with the launcher's public key
(`assets/rexuiz_pub.key`); an unsigned or tampered index is refused.
Each package is written as `NAME.part`, checked for its size and MD5,
then renamed; a package already there with the right size is skipped,
so a failed download (shown, with "Try again") resumes. Once done, the
directory is added and the maps are listed again. The download starts
only on a click (430 MB, perhaps over a phone's data plan). Nothing is
fetched at start-up otherwise.

Display: fullscreen (Alt+Enter), its resolution — Desktop (borderless at the
desktop's resolution, the default) or one of the screen's video modes,
largest first at its fastest refresh rate, which the screen switches to
(exclusive fullscreen; fewer pixels to draw) — and the window's size
(common sizes that fit the screen; not while fullscreen). Graphics, as
the command line's options and applied when the next map loads: a
preset (Low as `--low` without scorch marks; Medium halves the
textures; High, the defaults; Ultra, 16× anisotropic filtering), model
and map texture detail (`--picmip`, `--picmip-world`), texture
filtering (`--anisotropy`), lightmaps, sky, particles (`--no-particles`)
and scorch marks (`--no-decals`). DDS and KTX2 textures in BC1, BC2,
BC3 or BC7 go to the GPU as they are where it supports BC compression
(nearly every desktop GPU), with their own mipmaps, in 4 to 8 times less
video memory; other GPUs get them decoded. `seta r_texture_dds_load 1`
loads DarkPlaces' `dds/<name>.dds` replacements first. Graphics > Texture
compression (`gl_texturecompression`: 0 off, the default as in
DarkPlaces; 1 fast; 2 high quality; from the next map) compresses the
other textures too: to BC1 or BC3 on a GPU with BC compression, else to
ETC2 on one with ETC2 (most phones), else not at all.
`viewer_texture_compression_format` (`auto`; `bc` or `etc2`) picks one
when the GPU has both, for tests. Each one is compressed
once and kept in `~/.rexuiz/viewer-cache/textures` (deleting the folder
only costs the time to compress them again). On darkzone the textures
take 20 MiB of video memory instead of 154 MiB, in BC or ETC2; the first
load compresses them in about 1 s (BC) or 2 s (ETC2) on a 12-thread
desktop processor, 16 s for ETC2 in high quality.
`rexuiz-viewer --compress-textures [--etc2] [--data DIR]...` fills that folder (in ETC2 with `--etc2`)
for every map and model texture of the game data at once, with the
setting's effort (one thread per processor; for the 3308 textures of
Rexuiz, 3.5 s fast or 60 s high quality on a 12-thread Core i5-10600K,
1518 MiB of RGBA8 down to 208 MiB, 200 MiB of cache on disk per effort). In a game, "Apply now" in the Esc
menu's Graphics builds the renderer again on the same GPU, so texture
detail, filtering, lightmaps and sky change at once (the quality before
comes back if that fails); particles and scorch marks still change when
the next map loads.

The notify, chat and centred lines get the width they are drawn in
(the screen, 60% and 75% of it) as their areas' first width: egui
otherwise wraps a floating area's text at a narrow default.

Player: the name and the shirt and pants colours (`_cl_name`,
`_cl_color`, sent at the next join), the field of view (`fov`, degrees
across a 4:3 screen, 90 by default; wider screens see more at the
sides), the mouse sensitivity (`sensitivity`, 3, times `m_yaw` and
`m_pitch`, 0.022 degree a count) and an inverted mouse (a negative
`m_pitch`). Controls: each command (`+forward`, `+attack`, `weapnext`,
`impulse 5`...) with its keys; + waits for a key, a mouse button or the
wheel (Esc cancels), × unbinds, and Default keys restores Rexuiz's
(`defaultNexuiz.cfg`: W A S D, Space jump, Shift crouch, MOUSE1 fire,
MOUSE2 secondary, MOUSE3 zoom, MOUSE4 last weapon, MOUSE5 and E hook,
the wheel next and previous weapon, R reload, F use, Tab scores) plus
the viewer's own (N fly, T third person, O brightness, L lighting only,
V culling, Ctrl `+speed` when flying). Keys go by their place on the
keyboard, named as on QWERTY (W is Z on AZERTY); once a key was
pressed, its label on your layout shows beside it.

The settings are saved as they change in
`~/.rexuiz/data/rexuiz-viewer.cfg`, in DarkPlaces' syntax (`seta fov
"90"`, `bind w "+forward"`) and cvar names (`vid_fullscreen`,
`vid_width`, `vid_height`, `vid_refreshrate`, `gl_picmip`,
`gl_picmip_world`, `mod_q3bsp_nolightmaps`, `r_sky`,
`gl_texture_anisotropy`, `cl_particles`, `cl_decals`; the window's size
as `viewer_window_width` and `_height`), read at start before the
command line, whose options win. The viewer never writes the game's
`config.cfg`; while its own file does not exist, it takes `_cl_name`,
`_cl_color`, `fov`, `sensitivity`, `m_yaw` and `m_pitch` from it, and
nothing else. Delete the file to go back to the defaults.

The console (`console.c`): the key left of 1 (² on AZERTY) opens and
closes it over the top of the screen, Esc closes it. It keeps the last
2000 lines printed, with their colours; Up and Down recall the commands
typed before. The viewer runs `clear`, `echo`, `help`, `quit`,
`disconnect`, `connect HOST:PORT`, `map NAME`, `name NAME` and `color
SHIRT [PANTS]` (sent to the server too when on one), `bind`, `unbind`,
`unbindall`, `set`/`seta`, and the saved cvars (a name alone prints its
value, a name and a value sets it and saves it). On a server, any other
command goes to it as typed (`kill`, `ready`, `vote ...`, `cmd ...`).

The server's CSQC prints (`print_read`, `NET_TE_CSQC_PRINT`) fill in
their `{1}` arguments and `{COMMAND}` keys (`print_text_prepare`), then
go by kind: `PRINT_CENTER` to the centred messages, `PRINT_INFO` to the
notify lines, `PRINT_CHAT` and `PRINT_CHAT_SILENT` to the chat. The
centred messages (`print_center.qc`, and `svc_centerprint`) show under
the middle of the screen for `scr_centertime` (2 s) and fade in a
quarter second; one repeating lines already shown only lasts longer,
and one within half a second of the last adds its lines (the idle
countdown, "Stop idling! ... in N...", counts down so).

On a server, the weapon in hand is drawn by the viewer, placed and
turned as the server's view model (`viewmodelforclient`,
`RENDER_VIEWMODEL`): its origin is an offset in view space (forward,
left, up), its angles turn it (an alias model's pitch reversed). So it
drops while switching (`weapon_model_think`: pitch `-90 f f`) and the
melee weapon swings (`weapon_morph*`), at the server's update rate.
When the server shows two view models, a pair of the same weapon
(`akimbo_weapon_frame`), each hand's copy follows its own, the left
one's offset mirrored.
The muzzle flash shows on the right one only.

`NET_TE_CSQC_HIT` (`effect_hit_read`, sent when you hurt someone, or
the player you follow) plays `misc/hit.wav` to you alone, unless
`cl_hitsound 0` (Player settings, "Beep when you hit someone"; on by
default). The crosshair flash (`crosshair_hit_time`) is off in Rexuiz
and not ported.

World surfaces lose their back faces unless their shader says `cull
none` (Quake 3's default): map triangles are clockwise seen from their
front, flat faces and patches alike. This is what hides the black
inside-out copy of a cel-shaded map's walls (`_celshader`, `cel/ink`
with `q3map_invert`, as in vertical_v1), leaving only the outlines.
Models stay two-sided.

Chat (`console.c`): the server's text shows on screen, with its colour
codes; a line beginning with byte 1 or 3 is chat, in the lower left
above the HUD (the last 5 for 30 s, `con_chat` and `con_chattime`;
byte 1 plays `misc/talk.wav`, or `talk2.wav` before `\r`), the others
notify lines at the top left (the last 4 for 3 s). `messagemode` (T)
and `messagemode2` (Y, Z) open a chat line under the chat; Enter sends
it as `say TEXT` or `say_team TEXT`, Esc closes it, and the mouse is
captured again. In single player the line only shows. Third person
moved from T to H; a settings file written before keeps its own keys
(`viewer_binds_version`: T, Y and Z are given chat where free, and T
leaves third person for H only if it still had it).

The server list sorts by the column whose title was clicked (again:
the other way), by players at first, most first; names and maps without
colour codes or case, players by humans then bots, unknown pings last;
rows that tie keep the lowest ping first. Replies from IPv4 servers on the dual-stack socket
(`[::ffff:a.b.c.d]`) are matched to the IPv4 address queried, so their
ping is measured.

Without a map or `--play`, the window opens on the main menu (drawn with
egui; the menus are new, not Rexuiz's): type a server's `host:port` and
Join, find servers, pick one of the data's maps, or Quit. Find servers
asks the masters for 8 seconds, as `net_slist` does, and lists the
servers as they answer, the busiest first: name (colour codes removed),
map, game type, players (humans, `+` bots, / slots) and ping; a click
joins. A join runs in a thread (the
sign-on, then the server's DLC packages) while the menu says what it
does; the map then loads, after one frame saying so. An error (no
answer, a map that fails to load) shows in the main menu.

In a game, Escape opens the main menu on its own first tab, **Game**:
Resume (or Escape again), Leave the game, the server's items, the demo
controls, a hosted game's saves and the GPU report. The other tabs are
the main menu's: joining a server or playing a map from them leaves the
game first, and Options has the same sections, in two columns when
there is room, with Graphics' Apply now. Resume sits beside Credits
and Quit. The game keeps running under it (a server's connection
keeps polling) but gets no keys or mouse. Leaving a server sends
`clc_disconnect` three times, as `CL_DisconnectEx` does, then closes the
connection; when the server closes it, the main menu comes back and says
so. Escape no longer releases the mouse alone: the menu releases it.
Joining, a new level and Resume (or Escape) give the game the mouse
back at once, without a click; only a demo with its player keeps it.

When the server changes map, it sends `reconnect` (`Host_Reconnect_f`:
wait for the sign-on again), then the new level's `svc_serverinfo`; the
session counts the levels and forgets the last DLC list (a CSQC entity,
sent again). The game then ends without leaving: its connection goes to
a thread that waits for the new sign-on and DLC packages, as a join
does, and the game is built again on the new map.

On a server, a note at the top says whom the view shows, from
`STAT_SPECSTATUS` as `CSQC_UpdateView` reads it, with the spectator
note's words (`spectator_note_message`): Observing, Spectating a player
(and the keys to change), Dead; nothing while playing. The first-person
weapon is the server's (`STAT_SWITCHWEAPON`, the followed player's while
spectating), in its idle pose, shown while playing alive or following;
only your own entity's view is predicted, so following a player shows
their smoothed position. Entities with `EF_FULLBRIGHT` (the items) are
not lit, as without `RENDER_LIGHT`. The sound device opens once for the
window; each game stops every sound when it ends. Bullets are
projectiles that go through walls thinner than their penetration
(`bullet_leave_solid`), as in the game.

The server's effects play on a server: `pointparticles` and
`trailparticles` by effect number, numbered as `SV_ParticleEffectIndex`
does (DarkPlaces' 36 standard names, then each new `effect NAME` of
`effectinfo.txt` and of the map's `maps/<map>_effectinfo.txt`); impacts
(`NET_TE_CSQC_EFFECT_IMPACT`, `effect_impact_read`: the effect off the
wall, its decals and flashes, the ricochet one time in five); bullet
trails (`particles_zcurve_read`, each segment split into up to 32
straight pieces along its curve); the zapper's beams and shields
(`NET_CSQC_ZAPPER`, `NET_CSQC_ZAPPER_SHIELD`, `client/zapper.qc`: from
your gun in first person, else between its ends sliding over a server
tick; their particles, their looped sounds) and its lightning arcs
(`NET_TE_CSQC_ZAPPERLIGHTNING`, in the team's hook texture). Not yet:
gibs and casings from the server, team colours of the zapper's beams in
team games. Entities with an alpha draw translucent: each server model (but
sprites, which blend already) has one more set of copies whose
materials are alpha blended, in its first skin without colours; a taken
item stays there as a ghost (`g_ghost_items`, alpha about 0.13) until it
comes back. Powerups come only after their first respawn delay on a server
(`item_schedule_initial_respawn`).

`--no-window` builds the game (the map, or the server's after the
join; on a server, it then stays 20 s and builds the game again at each
map change), prints a line each time and stops, without a window: a check of the loading
on a machine without a display.

Without `--data`, the viewer mounts `~/Rexuiz/data`, then `~/.rexuiz/data`.
A map missing from that data but downloaded from a server is looked for in
the `dlcache` subdirectory: only the PK3 holding it is mounted (for example
`chronic_nex`).
`--dlc DIRECTORY` (the repository's `rexdlc`) mounts the DLCs of the
weapons the map places, as the game requires them when it precaches a
weapon (`dlc_require`): the super shotgun, the chainsaw, the zapper and the
flak are not in the game data, the game downloads them.
`--rm` places the weapons of the game's RM mode (`rm 1`, off by default):
the flak where a map puts the super shotgun, and the pry axe where it puts
the chainsaw. The rest of the RM mode (its menus,
skins and buffs) is not ported.
Sound plays on the system's default output device, mixed as DarkPlacesRM
does with Rexuiz's settings (`volume 0.5`, `snd_soundradius 1200`): a
sound fades linearly with distance (a weapon's over 2400 units), is shared
between the ears by its direction, and is halved when its origin is out
of the view's PVS. Your own weapon sounds play at full volume. The game's
sounds are Ogg Vorbis files asked for by their `.wav` names, as the engine
allows; beyond DarkPlaces, a sound missing as WAV and Ogg is also looked
for as `.opus`, `.flac`, `.mp3`, `.m4a`, `.aac`, `.aiff`, `.aif`, `.caf`
and `.mp2` (decoded by `rexuiz_assets::sound`), so new content can use
those. Surround files are mixed down to stereo, and loop points are read
from the tags of every format and from WAV `cue ` and `smpl` chunks. The weapons' fire and impact sounds play; rockets, electro balls,
fireballs and fire mines loop their fly sound as they go (silenced by
`misc/null.wav` when they end), and grenades and electro balls sound
when they bounce. The zapper's beam loops `zapper_fly` from where it
ends, and its lightning crackles (`misc/arc1`, `arc2`; the shield,
off by default, is not ported). The chainsaw runs
(`chainsaw_active_1`) while it cuts and falls quiet once ready (its idle
noise is off by default, `g_balance_chainsaw_noise 0`). Reloading a
magazine sounds, a rocket sounds when its
guiding starts, and with the strength each shot adds
`weapons/strength_fire.wav`. The strength also triples your damage on
others and quadruples its push (`g_balance_powerup_strength_damage 3`,
`_force 4`), fire included, and makes your own splash hurt and push
you 1.5 times as much. Port-O-Launch balls sound as they open a portal
(`porto/create`), bounce off slick walls, or fail (`porto/unsupported`),
and portals as they expire or give way to new ones (`porto/expire`). A
The announcer speaks to you
alone, at most once every 0.8 s: kill sprees of 3, 5, 10, 15, 20, 25
and 30 frags, `botlike` when your suicides bring your score to -5, and
airshots (a rocket, grenade or electro direct hit on a player in the
air), and the rifle's head shots and hits on a flying player
(`awesome`; the extra lines and printed messages are off by default). A
weapon switch sounds as the weapon in hand goes
down, and a slot key complains (`weapons/unavailable.wav`) about the
slot's weapon you lack or have no ammunition for, by turns among those
carried or on the map, as `weaypon_cycle_get` does. The player's sounds
play too:
the voice of its model (`sound/player/default.sounds`, then
`<model>.sounds`) when hurt (by the health left, at most every 0.5 s;
your own laser stays quiet above 43 health), dying or drowning; landing
after more than 0.3 s in the air (metal floors sound of metal), falling
into water, and the teleporters' and jump pads' sounds. As in Rexuiz by
default, jumping and running are silent: `--jump-grunt` turns on the
jump's grunt (`g_jump_grunt 1`) and `--footsteps` the footsteps
(`g_footsteps 1`, when running faster than 240 units/s). Items sound
when taken and when back; powerups beep for their last 10 s away and
tick over the last seconds of their effect. Doors and lifts sound as
they start and stop, buttons when pressed, and `func_rotating` and
`func_bobbing` play their `noise`, from the mover's centre. The map's
`target_speaker`s loop their `noise` where they stand, or play it once
each time a button or a trigger names them (after the trigger's `delay`),
with the volume and attenuation the engine sends (`ambientsound` bytes
wrap: a volume over 1 plays quieter). On Linux the
sound needs ALSA's development files to build (`libasound2-dev`);
`cargo build --no-default-features` builds without sound.

The HUD is Rexuiz's classic status bar (`client/sbar.qc`, as drawn with
`cl_rm_hud 0`), with the game's default positions on a console 600 units
high: health and armour at the bottom with their colours (red below 20,
white at 100, green above 200), every ammunition type held at the bottom
right of the centre (the current one lit, red below 10) or, for the
rifle and the flak, the current ammunition above the magazine; the weapon
bar on the right for 2 s after a switch or a weapon pickup; the
powerups' icons and seconds, blinking over the last 5; the elapsed time
at the top right; and the crosshair in the middle. Each slot's key shows on its
first weapon in the bar, in the engine's default font (`gfx/conchars`, a
16 by 16 character sheet). Not drawn yet: the RM mode's HUD.

Tab shows the scoreboard, as does dying (`cl_deathscoreboard 1`): the
deathmatch columns of Rexuiz's default layout (ping, packet loss, client,
name, then kills, deaths, suicides, best weapon and score), best score
first, in the Vera Sans font. You are #1; the figures at the spawn points
are listed as bots named after `bots.txt`. Killing one gives you a frag; any
death of your own, and a figure's death by a fall or lava, is a suicide
(`score_give_frag`), unless you hurt that figure in the 8 s before
(`g_maxpushtime`, kept 0.6 s ahead while the world hurts it): then the
frag is yours. The best weapon is the one that dealt the most damage,
with its hits per 100 shots: each shot counts its pellets or projectiles,
each hit on a living figure counts once (`server/weapon/score.qc`).

In first person you hold the weapon in hand: its `h_<name>.dpm` plays the
fire, idle and reload scenes of its framegroups, with the `v_<name>.md3`
gun on its `weapon` bone, at the eye along the view. It turns down and the
next one comes up while switching (`-90·f²` degrees of pitch), sways with
DarkPlacesRM's gun bob (`cl_bobmodel`) and is drawn in front of the world,
so it never pokes into walls. It is hidden in third person and once dead.

`--no-vsync` draws as many frames as possible to measure the FPS, which
show in the window title with the number of triangles drawn. The setting
`vid_vsync` does the same from `rexuiz-viewer.cfg` or the console, at the
next start: `1` (the default) waits for the screen, which caps the frame
rate at its refresh rate; `0` does not. `cl_maxfps` still limits the
frames when set.
`viewer_graphics_api` (Graphics menu; applied at the next start) picks
the graphics API: `auto` (the default: Vulkan, Metal on macOS, Vulkan or
DirectX 12 on Windows, and OpenGL when that fails), `vulkan`, `metal`,
`dx12` or `gl`. OpenGL is for GPUs and drivers without a working modern
API: on a UHD 630 it draws 25 to 35% fewer frames than Vulkan, and Mesa
forces its vsync unless `vblank_mode=0` is set. `WGPU_BACKEND` overrides
the setting.

Without vsync the viewer presents in mailbox mode where the system offers
it (the newest whole frame is shown, without tearing, and the GPU never
waits for the screen), else immediately. The colour controls (`v_gamma`,
`v_contrast`...) cost nothing at their neutral values.

Measured on 2026-12-19 against DarkPlacesRM's `timerefresh` (UHD 630,
1280×720, map accident, `cl_maxfps 0`, the same two spots), in frames per
second:

| Settings | Spot | DarkPlacesRM | Viewer |
|---|---|---|---|
| Default | A | 410 – 430 | 760 – 920 |
| Default | B | 265 – 365 | 610 – 705 |
| Low (`gl_picmip 4`, `gl_picmip_world 16`, no lightmaps, no sky, `v_gamma 1`) | A | 980 – 1,240 | 1,030 – 1,240 |
| Low | B | 610 – 795 | 795 – 900 |
`--no-culling` starts without visibility culling.
`REXUIZ_FRAME_PROFILE=1` in the environment prints, each second, what each
part of a frame took (its mean and its worst), and for each map how long
each step of its loading took.
A joined game or a demo loads on a thread of its own, the loading screen
still drawing. Full screen on X11, the viewer asks the desktop not to
compose its window (`compositor.rs`), as the original game does.
`--benchmark` measures like DarkPlacesRM's `timerefresh` command: 128 frames
at the camera position while turning from 0 to 360°, three times.
`--picmip N`, `--picmip-world N`, `--no-lightmaps` and `--no-sky` follow
`gl_picmip`, `gl_picmip_world`, `mod_q3bsp_nolightmaps` and `r_sky`; `--low`
sets them like a low-end configuration (4, 16, no lightmaps, no sky).
`--camera` puts the camera at a fixed position (Quake units, angles in
degrees) instead of the first spawn point, for reproducible views.

Controls, by key position (ZQSD on AZERTY, WASD on QWERTY): click to capture
the mouse, Escape to release it (and open the game menu). The viewer starts on foot at a spawn point,
with the game's physics: Space to jump, C (or Ctrl) to crouch. F switches
to flying through walls and back to walking; while flying, Space and C go
up and down, Shift speeds up. With `--camera` or `--benchmark`, it starts
flying. O changes the overbright factor (×2 by default, then ×4 and ×1),
L shows the lighting alone, V turns visibility culling on or off, T
switches to third person.

Skeletal models come in DarkPlaces' three formats, told apart by their
header and not their extension: ZYM, DPM and IQM (Inter-Quake Model,
version 2, which Blender exports). An IQM with joints and frames or
animations plays them like the others, its vertices following up to 4
joints each, and its joints are tags for attached models; an IQM
without them is drawn in its rest pose. Beyond DarkPlaces, glTF 2.0
models (`.gltf` with its files, or `.glb`) load wherever a model does:
items, weapons, map and mod models, and `--player-model`
(`rexuiz_assets::gltf` gives the details). Rexuiz's QuakeC only accepts
player models named `.zym`, `.dpm`, `.md3`, `.psk` or `.iqm`; the Rust
server also takes glTF ones (`sv_rust_gltf_playermodels`), so the Model
menu lists them too, marked "Rust servers only": a `models/player/*.glb`
or `.gltf` without a selector `.txt` appears under its file name. On a
DarkPlaces server the game falls back to its default model;
`tools/blender/gltf_to_iqm.py` converts a glTF character into an IQM
every server takes.

A player stands at each spawn point (`info_player_*`) and plays its idle
animation. In third person, your own model follows the rules of
`player_body_animation_update` (`body.qc`): running, strafing, walking
backwards, jumping, crouching. The model is the one of `_cl_playermodel`
(default `models/player/marine.zym`), which Options > Player > Model sets
with `_cl_playerskin`, from the entries of `models/player/*.txt` like the
game menu's selector; on a server the choice is sent at once
(`playermodel`, `playerskin`), in a local game it applies from the next
map. `--player-model PATH` overrides it and `--no-players` removes them. `--benchmark` places none, to
stay comparable with an empty game. The players at team spawn points
(`info_player_team1` to `4`) wear the red, blue, yellow or pink colours;
the others, `_cl_color` 102. Each holds the shotgun (you spawn with the
laser and the shotgun) in the `bip01 r hand` bone, like
`weapon_model_attach_to_player`: the `models/weapons/o_<weapon>.md3` model if
it exists, else `v_<weapon>.md3`. `--player-weapon NAME` picks the weapon
(`laser`, `nex`, `rocketlauncher`…); your own figure, seen in third
person, holds the weapon in your hand. These players are solid: a player box
(`PL_MIN`/`PL_MAX`, `CONTENTS_BODY` contents) stops walking and carries
whoever climbs on it, like `SUPERCONTENTS_BODY` in the engine; dropped items
fall through. The spawn point where you start stays free. Poses are
computed on the CPU, at most 60 times per second and only for visible
players.

Rendering uses wgpu (Vulkan, Metal or DirectX 12). It draws the sky and the
entities' items and weapons (lit by the light grid), and keeps only the
surfaces visible from the camera's cluster. Items fall to the floor as in
`item_drop_to_floor` (except with `spawnflags` 1), and weapons and powerups
marked `MF_ROTATE` turn at 100° per second. Animated shaders handle
`tcMod scroll`, `scale`, `rotate`, `transform` and `animMap` on the stage
that holds the image.

Walking follows `physics_player_frame` and `physics_move` from
`1vs1/qcsrc/client-server/physics.qc` with the values of
`1vs1/cfg/physics.in` (speed 400, 220 in the air, gravity 800, jump 300,
34-unit steps, friction 7, player box ±16 × −24..45, eyes at 35 units, 15
crouched). The physics step is at most 1/125 s. Also ported: swimming
(water, lava and slime slow you down, Space goes up, the view steers the
swimming, climbing out of water onto a ledge), teleporters
(`trigger_teleport`, speed kept, 0.1 s without control) and jump pads
(`trigger_push`, with the formula of `trigger_push_calculate_velocity` kept
as is). `func_wall` entities block like the world. Moving parts follow
`func.qc` (`movers.rs`): sliding and rotating doors (`func_door`,
`func_door_rotating`, opened on approach, linked when they touch), lifts
(`func_plat`), buttons (`func_button`), `func_rotating`, `func_bobbing`, and
`trigger_multiple`/`trigger_once`, which activate their targets. They carry
and push the player; a blocked door goes back the other way. The window
title shows the mode ("walking" or "flying").

Ladders (`func_ladder`, `func_ladder_touch`): in the air, on a ladder,
gravity is gone, ground friction applies and the view direction makes you
climb up or down; Space adds the jump speed. On the ground you walk
normally, as in QuakeC: you climb by jumping onto the ladder.

Health (`health.rs`, values of `1vs1/cfg/player.in`): 150 points at the
start, 0 armour; health goes down towards 100 (10 % of the gap per second,
after 10 s) and back up towards 100 after an injury (after 5 s). Armour
absorbs 60 % of the damage. Damage ported: `trigger_hurt` (1000 by
default, at most once per second), lava (4 per tenth of a second and per
immersion level), slime (2), drowning (5 every half second after 12 s under
water), falls (5 % of the speed lost beyond 1000, 50 at most) and crushing
doors or lifts (`dmg`, 10000 for crush indicators) at each blocked step.
Once dead, the view drops to the floor, your model plays the death
animation and you respawn 2 s later (`g_forced_respawn`,
`g_respawn_delay`) at your spawn point. The window title shows health and
armour. While flying, nothing hurts.

Items (`pickups.rs`, `item_give_to` and `1vs1/cfg/pickup.in`): you pick up
an item by touching its box. Health (5, 25, 50, 100) and armour (5, 25, 50,
100) add up to 999, then go back down towards 100; ammunition (shells 15,
rockets 25, cells 50); a weapon comes with its ammunition; a powerup adds
30 s (`g_powerup_addition 1`). The item disappears, then comes back after
`g_pickup_respawntime_*` (15 to 30 s, 120 s ± 10 for powerups). You start
with the laser, the shotgun and 40 shells. The title shows health, armour,
ammunition, number of weapons and powerups; each item picked up is printed
in the terminal. `item_bullets` gives 40 nails for the uzi; its
`models/items/a_bullets.mdl` is an MD3 despite its extension. Not ported:
keys, the mushroom, team-linked items and the effect of powerups (they only
count down).

Firing (`weapons.rs`, after `server/weapon/laser.qc` and `shotgun.qc`): left
click to fire, right click for the secondary fire (burst of 3 with the
shotgun, back to the previous weapon with the laser), keys 0 to 9 (top row)
and the mouse wheel to switch weapons. A key cycles through the weapons of
its slot that have ammunition, in the default `cl_weaponpriority` order. Only the laser, the shotgun, the
uzi, the rifle, the grenade launcher, the electro, the crylink, the HLAC,
the nex, the hagar, the super shotgun, the rocket launcher, the fireball,
the chainsaw, the tuba, the hook, the Port-O-Launch, the zapper and the
flak and the pry axe fire. As in `weapon_setup_shotdir`, the shot leaves 14
units in front of the eyes, shifted right and down by the `shot` tag of
`models/weapons/h_<weapon>.dpm`, and aims at the point under the crosshair.
Laser projectiles are drawn with `models/laser.mdl` (an MD3 despite its
extension), turned along their flight; its `deformVertexes autosprite` core
faces the camera (`shots.rs`, at most 16 projectiles shown at once).
Viewer addition: the model's trail stretches back towards the weapon to
show the path, up to 400 units; `--laser-trace N` changes that length and
`--laser-trace 0` keeps the game's look.
The rocket launcher (key 9, to pick up on the map; `weapon/rocketlauncher.qc`,
values of `weapons.in`) fires a rocket at 850 units/s for 5 rockets, once
per press. While the left button stays down, the last rocket turns towards
the crosshair (at most 90°/s, after 0.15 s). The right button detonates in
flight the rockets at least 0.2 s old, as long as the last one fired is
still flying. Explosion: 105 damage at the centre, 40 at the edge of a
150-unit radius, force 600. The rocket is drawn with `models/rocket.md3` at
twice its size, and leaves the `TR_ROCKET` trail. A rocket has 40 health: a
nearby explosion pushes it four times as hard as a player and can make it
explode in turn, at the next step. Your shots do not hit your rockets
directly (`g_projectile_use_clipgroup 1`); only explosions do.
The grenade launcher (key 4, to pick up on the map;
`weapon/grenadelauncher.qc`) throws a grenade for 4 rockets, straight along
the view rather than at the crosshair, with 200 units/s added along the
view's up axis. Left click (refire 0.8 s): 2000 units/s, falls and explodes
on the first wall or player, or after 30 s. Right click (refire 0.7 s): 1400
units/s, bounces (`MOVETYPE_BOUNCE`, half its speed into the wall kept,
resting on a floor below 60 units/s), explodes on a player or after 2.5 s;
it has 10 health and explosions push it 4 times as hard, so they can set it
off. Both do 70 damage, 38 at the edge of 140 units, force 400. Grenades
are drawn with `models/grenademodel.md3`, facing their flight, the bouncing
ones spinning at 1000°/s while in the air, and leave the `TR_KNIGHTSPIKE`
trail; they explode with `grenade_explode`. Not ported: the grenade's box
offset (`'0 -3 -3'` for bouncing ones, a point here) and the trail's offset
behind the model.
The uzi (key 3, to pick up on the map; `weapon/uzi.qc`) fires bullets like
the shotgun's pellets, one nail each, at 18000 units/s. Held, the left
button fires every 0.1 s: a first bullet (35 damage, force 50, spread
0.015), then sustained ones (20 damage, force 27, spread 0.05). The right
button fires single first bullets every 0.2 s. After any shot, a new press
waits 0.2 s. A bullet hitting a wall produces `machinegun_impact`.
The rifle (key 3 like the uzi, to pick up on the map;
`weapon/campingrifle.qc`) fires bullets on nails, 5 per shot, from a
magazine of 8 shots shown in the window title. An emptied magazine
reloads in 2 s; R reloads one that is not full. Left click (every 0.7 s):
a bullet at 35000 units/s without spread, 60 damage. Right click (every
0.12 s while held): a bullet at 20000 units/s, spread 0.008, 35 damage. A
head shot adds 100 or 15. Rifle bullets go through up to 56 (left) or 18
(right) units of wall or of a player without armour, losing damage on
the way out, with an impact where they enter and leave a wall. Not
ported: zooming, which shoots from the eye.
Shotgun, uzi and rifle bullets draw their trails (`tr_bullet`,
`tr_rifle`) over their first 8192 units. Each shot shows its weapon's
muzzle flash (`<weapon>_muzzleflash`, from the shot tag 48 units ahead,
`weapon_shotorg_visual`), and a rocket shows `rocket_guide` when its
steering starts. The shotguns, the flak, the uzi and the rocket launcher
also show a flash model on the barrel of the gun in hand (`weapon_flash`,
on the `shot` tag 5 units out, turned at random, additive and full
bright): `models/uziflash.md3` for 0.06 s, the uzi's playing its frames 2
to 10 as it fades in 0.1 s, and `models/flash.md3` for the rocket,
fading in 0.1 s. Each shot kicks the drawn view up by its weapon's
`recoil` (`punchangle`, from 2 to 5 degrees; none for the uzi, melee
weapons and the grapple), which settles at 10 degrees a second; the aim
does not move (`g_norecoil 0`, `g_recoil_extra 0`).
The fireball (key 9 like the rocket launcher, to pick up on the map;
`weapon/fireball.qc`) uses rockets; its projectiles have no model, only
their `firemine` or `fireball` trail. Left click (every 0.5 s, 8 rockets):
a fire mine, thrown at 1000 units/s plus 100 upwards from one of four
points around the gun in turn. It bounces like a grenade and vanishes
after 7 s or in a liquid. A living player touching it catches fire (100
damage over 5 s); you are safe from it until it has been more than 128
units from you for 0.3 s. Right click (every 2 s, 25 rockets): a 0.6 s
charge, then a fireball at 650 units/s. On contact it explodes (250
damage over 200 units, `fireball_explode`) and hits everyone else in sight
within 1500 units for up to 200 (`fireball_bfgdamage`); shot down or after
15 s, only the explosion. Every 0.1 s, mines (128 units) and fireballs
(256 units) set fire to one player in sight, preferring those not yet
burning (`fireball_laser`). Burning (`fire.rs`, after `fire.qc`) does its
damage every frame, shows `EF_FLAME` with its light, is put out by water or
slime, and spreads to the living players a burning one touches. Fire on
you counts as your own shot (`g_balance_selfdamagepercent`), even when
caught from someone else. Not ported: the expanding sphere of the
fireball's blast, the charge's flashes and the sounds.
The super shotgun (key 8 like the hagar, to pick up on the map;
`weapon/supershotgun.qc`) uses shells. It is a DLC (`--dlc rexdlc`). Its
pellets are projectiles,
drawn with `models/tracer.mdl` three times its size, that fly straight and
bounce off walls, showing `shotgun_impact` at each touch; after a bounce
they can hit you. Each pellet does 18 damage to the first player it
touches. Left click (every 0.8 s, 2 shells): 12 pellets from all three
barrels at 2500 to 4375 units/s, bouncing once. Right click (every 0.6 s):
the left barrel, then 0.2 s later the right one, 6 pellets each at 1500 to
2625 units/s, 1 shell each, bouncing twice.
The flak (key 8, to pick up on the map with `--rm --dlc rexdlc`;
`weapon/flak.qc`) uses shells, from a magazine of 6 shots that reloads in
2 s once emptied and fired again, or with the reload key; the window title
shows it. Hold the left click to charge, release to fire (every 0.8 s, 3
shells): 12 pellets at 4000 units/s, spread across, least at half a
second of charge and as much again at a full second. Right click (every
0.6 s, 4 shells): a bomb thrown with gravity that bursts on whatever it
touches into 18 slower pellets, mirrored off walls, or in all directions
after 10 s. Pellets fall, bounce at half speed (once, twice for the
bomb's), are drawn like the super shotgun's and do 18 damage; the bomb's
can hit you. While it charges, two yellow guide lines from the gun show
the pellets' spread across, closing and then crossing as the charge
grows (`rm_flak_charge_indicator_draw`, `particles/guideline`).
The pry axe (key 1, to pick up on the map with `--rm --dlc rexdlc`;
`weapon/pryaxe.qc`) needs no ammunition. Either click strikes 0.3 s later
(once a second): 120 damage to the first player or corpse within 60 units,
or `hagar_bounce` sparks on a wall. Keep the right button held past the
strike and the axe is thrown instead, spinning, at 2000 units/s: it hurts
the first player it touches the same way, then flies back through walls to
your hand; until it is back you cannot strike. Not ported: the empty
hands while it is away.
The chainsaw (key 1 like the laser, to pick up on the map;
`weapon/chainsaw.qc`, a DLC) needs no ammunition. The game only places it
with `g_balance_melee 1` and removes it otherwise, the default; the viewer
keeps it. Held, the left click saws the first player or corpse within 150
units every 0.05 s, for 100 damage at most every 0.5 s. The right click,
or R, swings (every 1.2 s): from 0.2 s on, 6 hits 0.1 s apart along your
aim, 60 damage each (`weapon_melee_attack`: 300 damage over a `count` of
5, which hits once more than its count).
The tuba (key 1 too, to pick up on the map; `weapon/tuba.qc`) needs no
ammunition. Each note (either click, every 0.25 s) hurts everyone else
within 200 units of you, walls or not: 25 damage, less with distance, and
a push away from you. A smoke ring (`smoke_ring`) rises from it. The notes
themselves are sounds, which the viewer does not play.
The grappling hook (key 0, to pick up on the map; `weapon/hook.qc` and
`hook.qc`) uses cells. Left click (5
cells) throws the grapple (`models/hook.md3`) at 1800 units/s; it latches
onto the first wall, player or corpse it meets and pulls you there with its
green rope (`particles/hook_green`, `physics_hook`): the rope reels in at
2000 units/s down to 50 units and pulls like a spring. Crouch to stop
reeling in, and to keep the grapple without holding the button; release
the button to let go. A latched player is pulled towards you too. The
first 2 s latched are free, then 5 cells burn every second. Falls do not
hurt while latched. Right click (every 3 s, 50 cells) drops a gravity
bomb (a grenade's model) with 5 times the gravity; where it lands it pulls
everyone else within 500 units towards it for 1.5 s, up to 25 damage in
all (`hookbomb_explode`). Your shots and blasts hit the grapple like a
6-unit corpse: it takes 60 % of their damage (`hook_damage`), and at 130
it breaks and hurts you by 6 (`g_balance_grapplehook_break_damage 10`, as
your own damage). Not ported: the bomb's spin.
The Port-O-Launch (key 0 too, to pick up on the map; `weapon/porto.qc` and
`portal.qc`, in `portals.rs`) needs no ammunition. Left click throws a red
ball and right click a blue one (`g_balance_porto_old 0`), from the eyes
at 2000 units/s, every 1.5 s and one of each colour at a time: a grenade's
model 4 times its size, tinted, with the `TR_WIZSPIKE` trail. A ball
bounces off slick surfaces and player clips, vanishes on the sky and after
30 s; on a player standing on the ground it opens the portal under them,
otherwise it opens one where it hits, if there is a free 96-unit cube in
front of the wall, out of liquids, with room for a player nearby. Red is
the way in (lit red), blue the way out (lit blue, sparkling with
`EF_STARDUST`); once both are open, touching the red one moves you out of
the blue one with your speed and view turned as if both walls were back to
back, telefragging whoever stands there. Each portal is drawn with
`models/portal.md3` and the skin of its state (`<model>_<skin>.skin`).
A blue ball that opens no portal closes both, connected portals vanish
after 15 s unused, and death closes them (`g_balance_porto_remove_on_death
1`). The game's default `g_portal_type 1` draws `portalwithcamera.md3`
from the `portalwithcamera` DLC, whose face shows the view out of the
other portal; the viewer cannot render that view and draws the classic
portal instead. Blasts wear down a waiting portal or the way out (200
health each, whole again at each teleport; the way in takes none); one
below 0 goes at once with its pair, each with `porto/explode.wav` and
`rocket_explode`. Not ported: projectiles and the standing players going
through, `g_portal_bidirectional`, the additive look of a waiting portal,
the fade of a closing one (it shows for 0.5 s, then goes) and the balls'
half transparency.
The zapper (to pick up on the map with `--dlc rexdlc`: it needs the
`rm_effects_v2`, `pryaxe_balls`, `rm_arc` and `zapper_v2` DLCs;
`weapon/zapper.qc`) uses cells. Held, the left click keeps a beam on, out
to 900 units: every 1/16 s it hurts the first player or corpse it meets for
13 damage, pushing 65, and takes a cell (`weapon_zapper_beam_think`); the
first tick comes at once. Released, it is ready again 0.3 s later. The beam
is drawn with `particles/zapper`, blue-white and additive, 8 units wide in
first person along the view, with the `RM_ZAPPER_TEAM2` and
`RM_ZAPPER_MUZZLEFLASH_TEAM2` particles at its ends. Right click (every
1 s, 7 cells) casts lightning out to 2000 units: 80 damage and a push of
200 to the first body it meets, or else it bounces off the wall with what
is left of its range, up to 5 times, but not off the sky; after the first
bounce it can hit you. Each segment flashes 5 additive `hook_green` lines
fading in 1/3 s, with `RM_LIGHTNING_TEAM2`, `electro_muzzleflash` and
`RM_HG_PLASMA_SHARD_EXPLODE_TEAM2`. Settings left at their defaults and not
ported: the shield, charging, arcs, heat and damage falloff
(`g_balance_zapper_secondary_shield`, `_accumulate`, `_arc`, `_heatup`,
`_damagefalloff_*`) and the spinning barrel. A
third-person beam starts where a first-person one does, not at the
outside model's barrel.
The electro (key 5, to pick up on the map; `weapon/electro.qc`) uses cells.
Left click (refire 0.6 s, 3 cells): a beam at 2000 units/s, drawn with
`models/elaser.mdl` (a Quake 1 model), that explodes on any contact: 65
damage, none at the edge of 150 units, force 200. Right click (refire
0.25 s, 2 cells): a plasma ball, `models/ebomb.mdl`, thrown along the view
at 900 units/s plus 200 upwards with a little spread; it bounces like the
grenade's, explodes on a player or after 5 s (50 damage, 150 units, force
200), has 5 health and is pushed 4 times as hard. A ball killed by a
beam's explosion becomes a combo: 80 damage over 250 units, which can set
off the next balls in turn. Killed by anything else, a ball explodes as a
ball. Both leave the `TR_NEXUIZPLASMA` trail and explode with
`electro_impact`, `electro_ballexplode` or `electro_combo`.
The crylink (key 6, to pick up on the map; `weapon/crylink.qc`) uses cells
and fires linked projectiles at 7000 units/s, drawn with
`models/plasmatrail.mdl` and leaving the `TR_CRYLINKPLASMA` trail. Their
force is negative: a hit pulls players towards the blast. Left click
(refire 0.4 s, 3 cells): 5 in a star, one along the aim and 4 on the
diagonals. Each bounces once off a wall, mirrored and without gravity,
with a splash at half strength (`crylink_impactbig`), and can then hit
you. On a player or a second wall it explodes: 18 damage, 1 at the edge of
80 units. Right click (refire 0.5 s, 4 cells): 7 in a horizontal line that
stops widening after 0.3 s; each explodes on the first wall or player
(`crylink_impact`, 18 damage over 3 units). Crylink projectiles that hit
nothing vanish after 5 s (2 s for the line's outer ones).
The nex (key 7, to pick up on the map; `weapon/nex.qc`) fires a hitscan
rail along the aim (left click only, refire 1.5 s, 10 cells). It goes
through every player on its way to the first wall: 110 damage each, force
600 along the rail. The rail is drawn by the `nex_beam` particle trail and
the wall shows `nex_impact`. A rail into the open sky can reach the
viewer's limit of 8192 particles per blend, so only its first part shows.
The hagar (key 8, to pick up on the map; `weapon/hagar.qc`) uses rockets
and draws its projectiles with `models/hagarmissile.mdl` and the
`TR_GRENADE` trail. Left click (every 0.125 s, 1 rocket): small missiles
flying straight at 4500 units/s that explode on the first wall or player
(`hagar_explode`; 37 damage, 15 at the edge of 65 units). Right click
(2 rockets a shot): a burst of 3 sticky mines 0.2 s apart, thrown along the
view and falling with gravity; the next burst comes 1.2 s after the first.
A mine explodes on a player or 0.5 s after its shot. On a wall it sticks,
and explodes 1 s later or as soon as anyone alive, you included, comes
within 60 units (54 damage, 37 at the edge of 120 units). Unlike the game,
a mine stuck to a moving platform stays where it stuck instead of riding
along (`MOVETYPE_FOLLOW` is not ported).
The HLAC (key 6 like the crylink, to pick up on the map; `weapon/hlac.qc`)
uses cells and fires laser bolts (`models/hlac_bullet.md3`) at 9000
units/s that explode on the first wall or player with `laser_impact`: 23
damage, 10 at the edge of 70 units. Held, the left click streams one bolt
every 0.1 s (1 cell), its spread growing from 0.01 up to 0.25; the right
click (every 0.8 s, 6 cells) fires 6 bolts at once, spread 0.07. Crouching
on the ground narrows the spread (to a quarter for the primary, three
quarters for the secondary). Bolts that hit nothing vanish after 5 s.

Effects come from the game's `effectinfo.txt` file, read by `particles.rs`
with the rules of `cl_particles.c` (counters per block, trails spaced by
`trailspacing`, `underwater` and `notunderwater` blocks) and drawn with
`particles/particlefont.tga`. A laser impact produces `laser_impact`, a
rocket `rocket_explode`. Each shotgun pellet hitting a wall produces
`shotgun_impact`: dark alpha-blended dust spinning on itself, and sparks
falling back. Its `count 0.2` and `count 0.5` add up from one pellet to the
next as in the engine. Both effects back off along the wall's normal
(`effect_impact_read`). Their `type decal` blocks leave a mark
(`decals.rs`): placed like `CL_SpawnDecalParticleForPoint`, laid flat on
the wall, it darkens what it covers and fades after `cl_decals_time`
(20 s) over `cl_decals_fadetime` (1 s). Particles with `bounce` bounce off
walls and floors (`cl_particles_collisions 1`), and `liquidfriction` slows
them down in water.

Effect lights light the scene: a flash that shrinks and dims for impacts
and explosions (`lightradius`, `lightradiusfade`, `lightcolor`, like
`CL_AllocLightFlash`), and a light following the rocket in flight
(`TR_ROCKET`, `lighttime 0`). Their lighting follows DarkPlacesRM's light
pass: colour × surface orientation × the attenuation of
`R_Shadow_MakeTextures` (`r_shadow_lightattenuationlinearscale 2`,
`dividebias 1`). At most 32 lights at once. Not ported yet: these lights'
shadows (they go through walls), specular highlights, coronas
(`lightcorona`), clipping marks at the edges of walls, marks on doors and
lifts, and `surfaceparm nomarks`.

When hit, a player standing on a spawn point plays `pain1` or `pain2` for
0.5 s (`pain_finished`); when killed, `die1` or `die2` at random, and its
box drops to 5 units high so that you can walk over the body. It respawns
after `g_respawn_delay` (2 s) at its starting point. Shots push it like you
(`damageforcescale 2`): it then follows the same physics as the player,
without input, until it stops. A fall hurts it like you, and can kill it.

On respawn, its body stays on the ground (`player_body_detach`): it falls
with `MOVETYPE_TOSS` (still once it lands, unless pushed upwards), stays
solid, and disappears 15 s after death (`g_player_corpse_fade_time`) with
the `morphed_damage_dissolve` effect. A body that is hit ignores 5 points of
each hit (at least 1 gets through) and is gibbed below -75 health
(`g_player_corpse_health_limit`); a fall hurts it from 150 units/s of lost
speed, with no cap. It slides along walls (`sv_gameplayfix_slidemoveprojectiles
1`) and stops dead on a floor. Not ported yet: more than one body at a time
per player (a new body replaces the previous one), your own body, and
picking another spawn point.

Blood, gibs and casings (`debris.rs`, from `client/gib.qc` and
`client/casing.qc`, with the game's default client settings, whatever
`cl_nogibs` and `cl_casings` say): every hit on a player or a body bleeds
`blood` where it lands, as much as the damage up to 200, and sounds
`misc/armorimpact` (armour took over 10), `misc/bodyimpact2` (over 30 hurt)
or `bodyimpact1` (over 10); over 50 hurt throws a chunk back, over 100 a
second one. A death 75 or more below 0, or a body shot past -75, comes
apart from the eyes with `misc/gib.wav`, `bloodshower`s, an eye, a skull,
arms, chests, legs and chunks, carried along with its speed. The pieces
bounce off the world (half the speed kept, resting on floors), the
chunks splatting with `misc/gib_splat0x` and blood on their first impact;
the others stay 14 to 16 s and fade over the last second, at most 100 at
once. The shotgun, super shotgun, flak, uzi and rifle throw shells or brass
from their model's `shell` tag, to the right and back, which clink on
landing and stay 5 s, at most 30 at once. A sky takes any piece away.
Only human gibs are drawn.

Double jumps, wall jumps and dodging are ported but off, as in Rexuiz
(`g_doublejump 0`, `g_walljump 0`, `g_dodging 0`); `--doublejump`,
`--walljump` and `--dodging` turn each on alone, with the game's other
settings. A double jump takes the jump key pressed again in the air
while rising slower than 150 units/s and sets the upward speed to 400,
once until the ground. A wall jump, jumping in the air within 10 units
of a wall, cancels the speed into it, pushes 133.7 units/s out of it,
divides the horizontal speed by 1.15 and jumps at 1.5 times the jump
speed (down when crouching), once a second from the same wall and after
0.5 s from another. A dodge, tapping a movement key twice within 0.2 s
on the ground, throws you that way at 600 units/s and up by 200, at most
every 0.5 s. All three play the jump sound, and the wall and double
jumps a `smoke_ring`. Not ported yet: `g_q2doublejump`,
`g_cpmdoublejump`, CPMA air control, lava's fire, the spawn
shield (`g_spawnshieldtime 0`), buttons and doors opened by shooting, keys,
`func_train`, `func_water` (no map uses it), secret doors and trigger
teams.
Server list (`serverlist.rs`, after DarkPlacesRM's `netconn.c`):
`rexuiz-viewer --serverlist [--no-masters] [--query HOST:PORT]...` does
what the game's browser and the `net_slist` console command do and prints
the servers that answer, lowest ping first. It asks the default masters
(`dpmaster.deathmask.net` and `dpmaster.tchr.no`, port 27950) for the
servers of game `Nexuiz` (Rexuiz keeps Nexuiz's network name) and
protocol 3, over IPv6 with both address families when the first master
has an IPv6 address. It then sends each server `getstatus` at 20 queries
a second, at most 4 a frame, after a 0.25 s pause following each master
reply, asks again after 4 s and gives up after 3 tries. The list stops
after 8 s, or once no server is left to hear from. `--query` adds a
server, as `net_slist_extra` does, and `--no-masters` skips the masters.
`rexuiz-viewer --connect HOST:PORT` joins a server for 8 s and reports how
far it got. The handshake and channel are in `netchan.rs`:
`getchallenge` once a second, at most 12 times, then `connect` with the
challenge; reliable fragments are acknowledged and put back together, and
late unreliable messages dropped. `client.rs` reads the server's messages
(`CL_ParseServerMessage` for DarkPlaces protocols: server info, sign-on
stages, prints, console text, sounds, baselines, client data, the
engine's temporary entities and more) and answers the sign-on stages:
the player settings (name "player", colour 0, rate 40000) and `prespawn`,
then `spawn`, then `begin`. It sends an empty input packet 72 times a
second (`cl_netfps`), as `CL_SendMove` does. The server's console text
runs as far as the connection needs: `sendcvar` gets its `sentcvar`
answer (Rexuiz drops a client that does not send `_cl_id`), `set` and
`seta` store a value, `rate` is stored and passed on; other commands are
listed. Set `REXUIZ_NET_DEBUG` to print each message's size and where its
reading stopped. Rexuiz's own temporary entities (types 100 to 134 of
`svc_temp_entity`: prints, notifications, impacts, casings, gibs, race
times, menus...) are read by `csqc.rs`, a port of the readers of the
client QuakeC (`client/net.qc` and the files it calls); they are decoded,
not yet shown. The client QuakeC's entities (`svc_csqcentities`: the 53
`NET_CSQC_*` types, such as scores, physics settings, projectiles,
markers, map votes and warpzones) are read the same way: each update is
kept as the list of values it carried, under the QuakeC field names, and
an entity whose type changes counts as new, as in `net_csqc_entity_update`.
`--connect` lists how many updates of each type came. The engine's entity
frames (`svc_entities` of DP5 to DP7, read by `entframe.rs`) update the
states of the entities the client keeps (origin, angles, model, frame,
effects, colours, attachments, lights, blended animation...); each input
packet then acknowledges the frames received since the last two packets
(`clc_ackframe`), as `CL_SendMove` does, so the server sends only what
changed. Against a Rexuiz server the join reaches sign-on stage 4 of 4
and every message reads to its end; nothing received is drawn yet. The
entity frames of DP1 to DP4 are not ported.

`--play HOST:PORT` joins the server, waits for the end of the sign-on
(20 s at most), then opens the server's map with the server running the
game: the map's own items and standing players are left out, each model
of the server's list gets copies (twice the entities using it at the
join, 4 to 64), and every frame the server's entities are drawn on them,
placed as `CL_UpdateNetworkEntity` places them (scale, angles with the
pitch of alias models reversed, alpha; `EF_NODRAW` hidden). The view
stands at your entity's eyes (its origin plus `STAT_VIEWHEIGHT`, 22 by
default), turns with the mouse and takes the angles the server sets;
the angles go back in each input packet. Doors and platforms (`*N`) move
where the server puts them. Keys follow Rexuiz's `default.cfg` by
physical place (so they hold on AZERTY): W A S D or the arrows move (at
the `cl_forwardspeed`, `cl_backspeed` and `cl_sidespeed` the server
sets), Space jumps, Shift, Ctrl or C crouch, the left and right buttons
fire (`+attack`, `+attack2`; fire also joins the game from observing), E
or the fifth mouse button hooks, F uses, the middle button zooms, the
digits pick weapons (`impulse 1` to `9`, 0 `impulse 14`), R reloads, the
wheel cycles weapons (`impulse 10` and `12`) and the fourth mouse button
takes the last one (`impulse 11`). `--connect` holds the forward key
once joined and reports how far your entity went. Movement is smoothed
between the server's frames as DarkPlacesRM does by default (`lerp.rs`):
the client clock stays between the last two server times
(`cl_nettimesyncboundmode 6`), and each entity, your view and the brush
models slide from their previous place to their new one over the time
between their two updates (0.1 s at most), and jump when teleported.
Your own movement is predicted as Rexuiz's client QuakeC does
(`predict.rs`): each frame's input is a numbered command (sent with the
one before, `cl_netrepeatinput 1`), the server tells the last one it ran
and, through its physics entity, its movement settings and your state
after it; the view starts from that state and runs the player physics
over the commands the server has not run yet, so it answers the keys at
once. Observers move as the server moves them, through walls (noclip).
Not ported in the prediction: moving grounds, ladders, skimming, the
CPMA double jump, vehicles, stair smoothing, `g_physics_fixed` and the
settings the viewer's physics lacks (air control and the like).
The server's sounds play through the viewer's mixer: each follows its
entity, yours play unspatialised, the static ones (`svc_spawnstaticsound`)
loop from the join, and the map's own ambient sounds are left to the
server; not yet their playback speed. `--connect` lists the sounds it
heard.
Attached entities (`tagentity`, as `CL_UpdateNetworkEntity`) stand
on their parent, on its bone `tagindex - 1` for a skeletal parent: the
players' bodies hang from their player entity and their weapons from a
hand bone. The first-person weapon (`RENDER_VIEWMODEL`) and your own
body (`RENDER_EXTERIORMODEL`), with what hangs from them, are not drawn
in the world. Not yet: MD3 tags, and the server's first-person weapon.
Entities wear their skin (`<model>_<n>.skin`, skin 0 past the last)
and, on models with colour masks (`_shirt`, `_pants`), their colours:
the `colormap` itself with `RENDER_COLORMAPPED`, else the colours of
the scoreboard slot it names (`svc_updatecolors`). The renderer bakes
colours into textures, so such a model gets 8 sets of 2 copies, each in
one look, retextured when a new look appears; past 8 looks at once, a
copy wears another's. `--connect` lists the player models it saw with
their skin and colours.
The HUD shows what the server's stats say (`nethud.rs`, as
`sbar_draw` reads them): health, armour, ammunition, the magazine, the
weapons carried (by the weapon numbers of the INIT entity), the weapon
switched to, powerup timers and the timer. The timer is `sbar_timer`
with the game's `sbar_increment_maptime 0`: with a time limit
(`STAT_TIMELIMIT`) it counts down, yellow under 5 minutes, red under 1,
seconds only in the last minute; without one it counts up from the
start; a warmup (a negative start time) counts down to its end, or up
when endless. While dead or observing (`STAT_SPECSTATUS` naming
yourself with bit 512) only the timer shows; on the map vote screen
(time over with a limit) only the scoreboard; before the server says
whom you view (`STAT_SPECSTATUS` 0), nothing but the scoreboard. While
Tab is held or dead (`cl_deathscoreboard 1`), the scoreboard lists the
server's scores (`score_player_read`, which sends only the fields that
changed) with the slots' names and colours, bots told by their `cv`
field, and the row of the entity you view highlighted, as Rexuiz does;
the best weapon column stays empty, other players' accuracy not being
sent. While it shows, `pings` goes to the server every 10 s and its
`pingplreport` answer fills the ping column (white at 80 ms to red at
300, `N/A` when 0) and the packet loss column (pink to red at 20%,
empty when 0). Players with a negative team, and named slots without
scores yet, are listed under the table as spectators, with only their
name, ping and client version; a slot without scores shows `>>>` for
its ping (arrows in Rexuiz's font). `--connect` presses fire, which
makes an observer spectate a player, and prints the HUD, the
scoreboard with pings, and the timer. Not yet: team tables and team
scores, the score and game-info panels, the RM HUD skin.
The projectiles (`netproj.rs`, as `client/projectile.qc`) fly with the
single-player shots' models, trails and flight sounds: interpolated
ones slide over a server tick, client-side ones are tossed or bounce
under the server's gravity, through the world and its movers.
`--connect` lists the projectile types it saw. Not ported there: the
nadgets' and the RM mode's projectiles, bullet models (their trails
show), the projectiles' collision sizes and the hook bomb's spin.
Sprite models (`.spr`, `.spr32`, Half-Life `.spr`; `sprite.rs` in
rexuiz-assets) draw as DarkPlacesRM's `R_Model_Sprite_Draw` does: a
quad of the current frame facing the view as the sprite's type says,
one unit nearer to the view, full bright, blended (additive for a
Half-Life additive sprite), its scenes played from when the entity's
frame began. In Rexuiz these are the chat bubble and the kill
countdown digits, which hang from the player: like your own body, what
hangs from the view entity shows only to others (`RENDER_EXTERIORMODEL`).
Not ported: the label and overhead sprite types (drawn facing the
view), lit sprites (`!` in the name), and sprite frame blending.
Static entities (`svc_spawnstatic`) are kept but not drawn yet; none of
the maps tried has any. `--connect HOST:PORT [COMMAND...]` sends the
commands at 2.5 s instead of pressing fire (`join kill` with a kill
delay shows the countdown) and lists the sprite entities it saw.
Skeletal models animate by `cl.time` and blend as
`CL_UpdateNetworkEntity` and `VM_FrameBlendFromFrameGroupBlend` do: when
an entity's frame changes, the new scene fades in over the time since
the change before, at most 0.1 s (`cl_lerpanim_maxdelta_server`) but at
least one network frame, while the old one keeps playing; the bone
matrices of the poses are summed by weight. A new entity starts on its
frame without a blend (DarkPlacesRM blends from frame 0). `--connect`
counts the players' body frame changes. MD3 and MDL models animate the
same way, their poses' vertices and normals summed by weight
(`Mod_MD3_AnimateVertices`): an MD3 frame is a scene of one pose at
10 fps, an MDL frame or frame group a scene at one over its first
interval, unless a `<model>.framegroups` file gives the scenes. That
file reads as `Mod_FrameGroupify` does: optional fps (20) and loop
(on), and scenes bounded to the model's poses (the turret
`ewheel-base2.md3` names groups past its last). `--connect` lists the
MD3 and MDL models whose frames changed (on a CTF map: the flags).
Not ported: frames sent with `E5_COMPLEXANIMATION` (their four groups
and skeletons).
Not yet: the client QuakeC's drawing (the timer
while dead, the other HUD panels, ping and packet loss, spectators and
teams on the scoreboard), drawing static entities.

The server names its DLC packages (`dlc_read`); `--play` waits up to
3 s after the join for that list. A package already mounted (its
`rexdlc_<name>.serverpackage` found) is kept; one in a `dlcache`
(`zzz-rexdlc_<name>.pk3`) is mounted, as `curl --pak` loads a pack
downloaded before; the others are downloaded
([`dlc.rs`](../rust-assets/src/dlc.rs), shared with the Rust server) from the first
repository the server names whose `dlc_list.txt` answers, into
`~/.rexuiz/data/dlcache`, while the connection keeps going. A download
is kept only when it is an archive holding its `serverpackage` marker;
each request has 120 s and each package 1 GiB at most. Not yet: the
DLC's client configs (`rexdlc_<name>_client.cfg`), its extra packages
and sounds, and downloads while already in the game.

The player's own DLC come first, as the game's menu loads them at start
(`dlc.qc`): the weapon model cvars choose them. With the defaults (all
0) that is `newnex`, the Nex model every Rexuiz client shows; a local
map mounts it when a `dlcache` has it, a join downloads it.

| cvar | DLC |
| --- | --- |
| `cl_oldnexmodel` | 0 `newnex`, -1 `xonnex`, 2 `n11nex`; 1 the base model |
| `cl_lasermodel` | 1 `xonlaser` |
| `cl_glmodel`, `cl_hagarmodel` | 1 `xongl`/`xonhagar`, -1 `n23gl`/`n23hagar` |
| `cl_rlmodel` | 1 `xonrl`, 2 `qanrl`, -1 `n23rl` |
| `cl_sgmodel`, `cl_uzimodel` | -1 `n23shotgun`/`n23uzi`, -2 `n11shotgun`/`n11uzi` |
| `cl_electromodel` | -1 `n23electro` |

On a server, the Nex's beam (`particles_nex_beam_read`) draws its muzzle
flash and `nex_beam` from the gun to the hit.

Encryption (`d0_blind_id`), downloads, the old NetQuake connect request
and the QuakeWorld protocol are not ported.

`cargo test -p rexuiz-viewer -- --ignored` (needs the game data installed)
makes a player walk and jump from each spawn point of `accident`, tries
each teleporter of `accident` and each jump pad of `silvercity`, makes a
player swim in `slimepit`, climbs the ladders of `desertfactory`,
`nr_piece-o-cake`, `ons-reborn` and `turret_test`, checks that
`trigger_hurt` kills, picks up each item of `accident`, `silvercity`,
`dieselpower` and `toxic`, and checks lifts, doors, buttons and triggers on
several maps.

Limits: MD3 models stay on their first frame, the players' weapons are not
animated (no firing), and there is no `rgbGen` or `deformVertexes` (except
the projectiles' `autosprite`), no layered cloud sky and no shadows.
Culling combines cluster visibility and the view frustum, for surfaces as
for models.
