# Rexuiz server in Rust

A Rexuiz server that runs the game's own server code: the QuakeC compiled
into `progs.dat` (in `rexuiz.pk3`, from `1vs1/qcsrc/server`). Every mode
and rule stays Rexuiz's, and a new `progs.dat` from upstream is picked up
as it is. The server speaks DarkPlaces' protocol, so both clients can
join it: the official Rexuiz client and the Rust viewer.

Both directions stay supported: the Rust viewer keeps playing on Rexuiz's
own servers, and the official client on this one. Things only the Rust
client and server do together will be keyed on the client's name and
build (`cmd clientversion rexuiz-rs-bN`).

## Steps

1. **Virtual machine** (done): `progs.rs` reads `progs.dat` and
   `vm.rs` runs its functions.
2. **World:** the engine's built-in functions (`svvm_cmds.c`,
   `prvm_cmds.c`), entities, traces on `rust-assets`' collision, and
   movement (`sv_phys.c`). A map and its entities spawn and run, with
   bots. *Done* (below).
3. **Network:** connection and sign-on, entity updates, CSQC entities,
   sounds and stats (`sv_main.c`, `sv_send.c`). The Rust viewer joins.
   *Started:* the handshake, the sign-on, the clients' commands and
   moves, the messages (prints, sounds, effects, `Write*`), entity
   updates (DP7 frames and CSQC entities), stats and map changes are
   done. The viewer and Rexuiz's own client join, play and follow map
   changes, and download the client game from it. *Done.*
4. **Players:** input and movement (`sv_user.c`): moves, prediction,
   and the engine's own walk for programs without `SV_PlayerPhysics`.
   The official client joins and plays. *Done.*
5. **Hosting:** the viewer's Create tab starts this server, Rexuiz's own
   kept as a fallback. *Done.*
6. **Rust client and server together:** extras for clients named
   `rexuiz-rs` (below). First: the map's packs over the game
   connection, fast.
7. **The game's rules in Rust:** QuakeC functions of `progs.dat` done
   in Rust, one at a time, each checked against the QuakeC (below).
   *Started* with health and armour.

## The virtual machine

`Progs::parse` reads version 6, the format of Rexuiz's `progs.dat`
(CRC 5927: 204,966 statements, 4,099 functions, 180 built-ins). It checks
what DarkPlacesRM checks when loading: the tables' bounds, the operands'
global slots and the jumps' targets. Rexuiz's code uses only the 66
classic opcodes, so the FTE and DarkPlaces extensions are refused.

`Vm` follows DarkPlacesRM's `prvm_execprogram.h`:

- **Values:** every slot is 32 bits, read as a float, or as an integer
  for an entity number, a field offset, a function index or a string.
- **Truth:** a value is true when its bits other than the sign are not
  all zero, so `-0.0` is false (`FLOAT_IS_TRUE_FOR_INT`).
- **Calls:** a call saves the callee's locals and copies the arguments
  into them. The return value always takes 3 slots.
- **Pointers:** `ADDRESS` gives `entity * entity_fields + field`, and
  `STOREP_*` writes there. Writing into the world entity is allowed with
  a warning (`Vm::warnings`).
- **Strings:** bytes, not UTF-8, as Quake's font has its own characters
  past 127. A string value is either a constant from the file, a
  temporary string that lives until the outermost run returns
  (`Vm::temp_string`), or an engine string kept until it is freed
  (`Vm::alloc_string`, for `strzone`). The engine's values start at
  `0x40000000` (`PRVM_KNOWNSTRINGBASE`). Temporary strings grow, as the
  engine's buffer does, up to there (1 GiB): a campaign level's
  worldspawn reads every map's info in one run. An empty one takes no
  room (the last string's ending zero).
- **Errors:** division by zero gives 0, as DarkPlacesRM does without
  `developer`. A runaway loop (10,000,000 jumps), an entity or field out
  of range, a null call or a stack overflow stops the run. The error
  carries the QuakeC call stack, and the VM can run again afterwards.
- **Engine fields and globals:** those the engine needs and the program
  lacks are added after the program's own, as `PRVM_Prog_Load` adds them.

Built-in functions are a `Builtins` implementation, called by number.
They read their arguments with `Vm::parm*` and answer with
`Vm::set_return*`.

## The game's rules in Rust

`rules/` lists QuakeC functions the VM runs as Rust code instead
(`vm::Rule`), their logic in the `rexuiz-game` crate, which the viewer's
offline game shares. A rule names the entity fields, globals and
functions it uses; a program lacking one keeps its QuakeC. A function
the program also has as a function global (the plugins' hooks, `var`,
which the modes set) is called through that global's value. Some rules
only read (`RuleRun::Reads`, through `vm::RuleCtx`): their result comes
from their arguments and that state. Others act (`RuleRun::Acts`,
through `vm::RuleEnv`): they write fields and globals and call other
functions, Rust rules or QuakeC, as the QuakeC did. `progs.dat` is not changed: a call to such
a function runs the Rust rule, which reads the arguments where the
function would (the first 8 in `OFS_PARM0`…, the next in FTEQCC's
`EXTPARM#0`…) and gives its result. A `progs.dat` whose function is
missing or has other parameters keeps its QuakeC, and so does a call the
rule gives no result for.

Each rule also carries the fingerprint (`Progs::fingerprint`) of the
compiled QuakeC it was ported from. A newer game release whose function
does something else keeps its QuakeC for that function alone, and the
server prints `Rust rule <function> left to QuakeC: its QuakeC code is
not the one ported` when it loads the program. The fingerprint reads the
code, not where a build put things: locals by their place, variables by
their name, constants by their value, strings by their text, fields and
functions by their names. Two builds of the same QuakeC give the same
fingerprints (all 3,918 functions of the release and of its source
rebuilt with gmqcc). A constant turned into a constant expression the
compiler folds now counts as a change: the function stays QuakeC, which
is safe. A rule ported again gets the new fingerprint.

The rules follow the `1vs1` submodule's revision, which moves to
upstream's latest. A Rexuiz release older than it keeps the QuakeC of
the functions changed since. `build-progs.sh` builds that revision's
game code as a release would (gmqcc from the `gmqcc` submodule, 1vs1's
Makefile, all in `target/progs`): `progs.dat`, `csprogs.dat`,
`menu.dat`, `rexuiz-extra.cfg`, the translations, and
`rexuiz_qc-COMMIT.pk3` holding them. That pack, in a server's game
folder, goes over the release's `rexuiz.pk3` (the server offers its
`csprogs.dat` to the clients); removing it brings the release back. The
ignored tests run on them with `REXUIZ_TEST_PROGS`, and then require
every rule installed:

    REXUIZ_TEST_PROGS=$(rust-server/build-progs.sh | tail -n1) \
        cargo test --release -p rexuiz-server --locked -- --ignored

Without it they run on the installed release, its rules left to QuakeC
listed. `REXUIZ_TEST_ONLY=anim_set,body setup` keeps, of
`rust_damage_keeps_games_identical_in_rare_cases`, the cases whose
name, or the name of the function they call, holds one of the words: a
rule's own cases in seconds instead of a minute, to check that a
change to one line of it is seen. It keeps, too, the lockstep games of
`rust_rules_keep_games_identical` whose settings hold one of the
words (`akimbo`), printing how often the rules named ran in Rust. In those cases player 4 counts as a person
with no connection, so that what only people get (announcements,
taunts) runs in both games. A rule that
inlines another function's code (a macro is part of the function) is
checked for its own function only.

### Generated rules (`qc2rs`)

Besides the rules written by hand, `qc2rs` (`src/qc2rs.rs`) makes one
from the bytecode of each other QuakeC function: the same statements in
Rust, bit for bit (each opcode as the VM runs it, the same errors, the
jumps counted against the runaway limit), the fields, globals,
functions and strings named as a hand-written rule names them, and the
function's fingerprint, so that a rule runs only on the code it was
made from. It refuses what it cannot keep exactly: a local or a
temporary read before it is written on some path, a parameter slot
read other than by a call, `OP_STATE`, more than 8 parameters, a string
that is not UTF-8, a global whose name `install_rules` would find elsewhere.
On the 1vs1 program it makes all 3,916 functions.

`build.rs` runs it at build time when `REXUIZ_QC2RS_PROGS` names a
`progs.dat` (for instance `target/progs/1vs1-*/progs.dat` from
`build-progs.sh`), for the functions with no hand-written rule; nothing
generated goes into git. Unset, the list is empty. They install after
the hand-written ones (a function keeps its first rule).
`sv_rust_generated` (1): 0 gives them all back to QuakeC;
`sv_rust_rules 0` too, with the others. The tool alone prints them:

    cargo run -p rexuiz-server --bin qc2rs -- progs.dat sv_rust_generated name... | --all

The ignored lockstep tests build faster with `--profile qc-test`
(the server at `opt-level` 2, incremental, the dependencies as in a
release).

`every_rule_answers_like_quakec`, one of them, calls every rule directly,
with many arguments and entities, in games of 13 kinds, and compares its
answer and the game after it with the QuakeC's: it reaches what bots
never do. It takes about 10 minutes; `REXUIZ_TEST_ONLY=name,name` and
`REXUIZ_TEST_GAMES=text` limit it to some rules and games, and
`REXUIZ_TEST_COVERAGE=file` lists the QuakeC statements that ran. Run it
without network access: nothing in it needs any.

A rule stops with the QuakeC's own errors where its loops or calls would
never end: 1,024 calls deep, or 10 million fields read by one rule. The
thread that runs a server needs `host::STACK_SIZE` bytes of stack for it.

- `sv_rust_rules` (1): 0 runs the QuakeC of every rule, 1 the Rust
  rules, 2 both: the QuakeC result is used, and a Rust result that
  differs is counted and logged (the first 5 per rule and map, with the
  arguments). A rule that acts cannot run twice: 2 runs its QuakeC, and
  the lockstep test below checks it.
- One cvar per rule (1), 0 giving that rule alone back to QuakeC:
  - `sv_rust_rot_regen`: `player_calc_rot_regen` (`server/player.qc`),
    health, armour and jetpack fuel moving towards their stable values
    each frame.
  - `sv_rust_teams`: `team_is_different_teams` (`server/team.qc`),
    whether two entities are foes, asked on every hit, kill and pickup,
    and `team_teams_count`, the players counted on each open team (by
    rank with `g_balance_teams_use_rank`) when teams are balanced, and
    `team_teams_allowed`, the teams a player may join (the map's, the
    least stacked for a stacker, its side with `bot_vs_human`), and
    `team_fast_switch_allowed`, whether a team change may skip dying,
    and `team_next`, the next open team, and `client_team_change`
    (`server/client.qc`), a client asking for a team (or the smallest).
  - `sv_rust_tenacity`: `rm_buffs_tenacity_damage`
    (`server/rm/buffs.qc`), the damage a player with the Tenacity buff
    takes.
  - `sv_rust_player_regen`: `player_regen` (`server/player.qc`), which
    acts: each frame, a player's health and armour drift with the
    plugins' modifiers (`plugin_chain_player_health_armor_mods_set`,
    still QuakeC), and a player rotted below 1 health dies through its
    `event_damage`.
  - `sv_rust_damage`: `damage` (`server/damage.qc`), which acts: every
    hit's way in. The Medic buff, god mode, the always lethal death
    types, independent players, friendly fire and the damage mirrored
    back, self damage, the plugins' modifiers, head shots, the hit sounds
    and counts, the push and the stealth lost, then the target's
    `event_damage`. The functions it calls stay in QuakeC unless they
    have a Rust rule.
  - `sv_rust_player_damage`: `player_damage` (`server/player.qc`), the
    players' `event_damage`, which acts: the plugins' handling,
    RocketMinsta's plasma lock, buffs and cloak, the armour's share, the
    pain (sounds, animation, the bots' aim thrown off), the view's kick,
    who pushed whom, and death (obituary, weapon thrown, corpse, respawn
    time). The builtins it calls (`random`, `vm_sound`…) are called in
    the QuakeC's order, so the random numbers stay the same, and it
    passes the program's own string constants (`Rule::strings`): a
    temporary string would shift the numbers of the ones after.
  - `sv_rust_damage_radius`: `damage_radius` (`server/damage.qc`), splash
    damage, which acts: every entity within the radius (through warp
    zones) hurt by how near it is and by how much of it the blast sees,
    pushed away, then the entity hit directly in full. Its 10th argument
    comes through `EXTPARM#1`.
  - `sv_rust_buffs_ignite`, `_arc`, `_vampire`, `_endurance`, `_conduit`
    and `_reaper`: RocketMinsta's buffs on damage (`server/rm/buffs.qc`,
    `rm_buffs_*_damage` and `rm_buffs_reaper_frag`), which act: Ignite
    sets fire, Arc arcs to neighbours, Vampire heals the attacker,
    Endurance spreads damage over time, Conduit pools it to give back,
    and a Reaper's kill takes the victim's buffs. Their arithmetic is in
    `rexuiz_game::buffs`.
  - `sv_rust_buffs_medic`: `rm_buffs_medic_damage`, which acts: a
    Medic's hits on team mates and on himself heal, and hurt foes less.
  - `sv_rust_buffs_names`: the buffs' names, colours and lists
    (`client-server/rm/buffs.qc`: `rm_buffs_TypeToName`, `_NameToType`,
    `_TypeToFullName`, `_NameToFullName`, `_TypeToColor`,
    `_TypeToIndex`, `_ParseList`, `_TypeToList`,
    `_TypeToExpandedName`), from the table in `rexuiz_game::buffs`.
    Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_buffs_mods`: the buffs' modifiers on their plugin chains
    (`server/rm/buffs.qc`): Stealth's alpha (`rm_buffs_player_alpha_mod`,
    shown again by firing and capturing), Haste's fire rate and speed,
    Supply's pickups and clips, Wrath's and Supply's nadget factors,
    Guard's health and armour (`rm_buffs_player_health_armor_mods_set`),
    the Shiki point at spawn, and Endurance's damage over time
    (`rm_buffs_endurance_dot_*`). Default `1`; `0` leaves them to the
    QuakeC.
  - `sv_rust_buffs_pickup`: the buff pickups (`server/rm/buffs.qc`:
    `Buffs_BuffPickup_*`, `rm_buffs_set_cooldown`,
    `rm_buffs_set_initial_cooldown`): who may take one (stacking,
    replacing), their cooldowns and waypoints, their turn each frame
    (taken back from an owner who lost the buffs or died), touches with
    the lock-on, resets and team swaps. Their setup and random spawns
    stay in QuakeC. Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_buffs_give`: the buffs given (`Buffs_Description`,
    `rm_buffs_notify`, `target_buffs_use`): their coloured descriptions,
    the announcement to all, the big print and sound for the player, and
    the `target_buffs` map entity. Default `1`; `0` leaves them to the
    QuakeC.
  - `sv_rust_hud_messages`: the messages to a real client's HUD
    (`server/rm/damage.qc`, `bigprint.qc`, `hud_flash.qc`): the damage
    numbers (where seen, and taken), the big prints (to a player and its
    spectators, to all, to players and spectators) and the screen flashes
    (a colour or the team's, with their defaults). Default `1`; `0` leaves
    them to the QuakeC.
  - `sv_rust_heal_effects`: the heal effects (`server/rm.qc`): the
    particles where a player is healed (not shown to enemies who cannot
    see it) and the Medic's emitter following its patient. Default `1`;
    `0` leaves them to the QuakeC.
  - `sv_rust_random_bits`: `rm_randombit` (one set bit at random, each
    as likely) and `rm_randombits` (several). Default `1`; `0` leaves
    them to the QuakeC.
  - `sv_rust_portals`: the porto's portals (all of `server/portal.qc`):
    their setup (`portal_init`), spawn where a shot hit, states (waiting,
    in, out, broken), connection, removal, damage, lifetime, visibility
    (`portal_customize`), network message, touch and teleport, and the
    plane and edge helpers. Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_warpzones`: the warp zones (`client-server/warpzone.qc`,
    `server/warpzone.qc`, all of both): their transforms and
    accumulators, traces (lines, boxes, falls, triangles) through them,
    finding one from a box or what is near through them, players and
    projectiles teleported (out of solid on the other side), their
    shadows, the reference systems of what went through, and the zones'
    spawn, set-up from their brushes, network messages and DLC.
    Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_angles_transforms`: the angle transforms under the warp
    zones (`client-server/anglestransform.qc`): turns applied, combined,
    inverted, normalized and their roll cancelled. Default `1`; `0`
    leaves them to the QuakeC.
  - `sv_rust_func_entities`: the effect and special brush entities of
    `server/func.qc`: stardust, point particles and sparks, rain and
    snow (set up and sent to clients), ladders, water, no wall jump
    zones, magic walls (fading out and back when used or touched), the
    generic squishing of a blocked mover, the fourier and vectormamamam
    movers and their controllers, the entity movers and timers, and
    the doors' helpers (trigger field, touching parts, start open,
    reset, the bots' walk through doors). Default `1`; `0` leaves them
    to the QuakeC.
  - `sv_rust_hints`: the hints (`sv_hints`): kept in `_hint<n>` cvars,
    sent on demand (`cmd hint <n>`) or at connection, the game menu's
    item. Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_progress_bars`: the progress bars sent to players (made,
    set, sent to a player's viewers, removed). Default `1`; `0` leaves
    them to the QuakeC.
  - `sv_rust_warfog`: the war fog (`g_warfog`): players fading with
    distance, the clients' fog. Default `1`; `0` leaves it to the
    QuakeC.
  - `sv_rust_teleport_push`: the teleporters' and pushers' last pieces:
    the teleport message to the client and its spectators, the cached
    cvars, a used teleporter or jump pad taking its user's team,
    velocity pads. Default `1`; `0` leaves them to the
    QuakeC.
  - `sv_rust_lights`: the Quake light entities (`light` removed, the
    wall torch and the large flame). Default `1`; `0` leaves them to
    the QuakeC.
  - `sv_rust_sound_precache`: a numbered set of sounds precached
    (`sound_random_precache`). Default `1`; `0` leaves it to the
    QuakeC.
  - `sv_rust_entity_helpers`: the entity helpers of `server/entity.qc`:
    dropping to the floor once all is spawned, the per-player copies
    after a spawn function (`g_per_player_entities`), angles brought
    near others, removal from a linked list, a replaced spawn
    function's class name, a random place on the map (keys, runes,
    buffs, monsters). Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_weight_buttons`: the buttons pressed by weight
    (`server/func_weight_button.qc`): pressed by what lands on them,
    kept down while something stands on them, released and reset.
    Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_cameras`: the fixed cameras (`server/func_camera.qc`):
    their setup, their target, their view and what is sent to clients.
    Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_misc_entities`: the entities of `server/misc.qc`: model
    entities, entities attached to or following others, the spike
    shooter and its spikes, lightning between two points, the Quake 2
    teleporter, lasers (aimed, hurting, detecting, sent to clients,
    switched), trees and explosive barrels. Default `1`; `0` leaves them
    to the QuakeC.
  - `sv_rust_dlc`: the server's DLC code (`server/dlc.qc`, all of
    it): the DLCs and extra packs a map, its files or the settings need,
    downloaded (from the first repository that answers) and loaded,
    their settings files (`require` lines, models, cvars set for the map
    and put back after it), the list sent to the clients and the
    `dlc_*` server commands. Default `1`; `0` leaves it to the QuakeC.
  - `sv_rust_buffs_think`: the buffs on a player each frame
    (`server/rm/buffs.qc`: `rm_buffs_player_think`, `_player_clear`,
    `rm_buffs_give`, the model over a player's head `Buffs_Model_Send`,
    `_Update`, `_Overhead_Customize`, the Medic's team waypoint
    `Buffs_SetTeamWaypoint`, `_RemoveTeamWaypoint`,
    `_TeamWaypoint_VisibleForPlayer`): the buffs in effect, what one
    gained or lost does (Supply's clip and ammunition, Guard's health
    and armour, the others' states), the Vampire's and Conduit's turns
    (`Buffs_ApplyVampire`, `Buffs_ApplyConduit`). The notices and the
    pickups stay in QuakeC. Default `1`; `0` leaves
    them to the QuakeC.
  - `sv_rust_corpse_damage`: `player_corpse_damage` (`server/player.qc`),
    which acts: corpses take some damage, and gib past
    `g_player_corpse_health_limit`.
  - `sv_rust_heal`: `rm_heal` (`server/rm.qc`), healing, which acts:
    health and armour up to their limits, rot paused, the Conduit fed,
    effects and sounds, a push.
  - `sv_rust_score_compare`: `score_compare_players` (`server/score.qc`),
    which of two players ranks first, by the priorities of their score
    fields. Sorting the scoreboard made it the costliest QuakeC: with 16
    bots, a frame went from 2.27 ms to 2.13 ms on average. Compared on
    `aggressor` with 8 bots: 31,373 calls, no difference. The same cvar
    switches `score_compare_teams`, the teams' order (69,426 calls
    compared in team deathmatch, no difference).
  - `sv_rust_weapon_info`: `weapon_info` (`common/weapon.qc`), the
    entity describing a weapon number, the dummy one for none (its
    table read as FTEQCC's array getter does: fractions cut, NaN and
    past the end the last element).
  - `sv_rust_akimbo`: `akimbo_owner`, `akimbo_ghost_get_if_exists`,
    `akimbo_weapon_have`, `akimbo_active`, `akimbo_weapon_rate_factor`
    and `akimbo_weapon_setup_shotdir_hanlde` (`server/akimbo.qc`), a
    ghost's player, a player's ghosts, whether a ghost holds a weapon,
    which hand an entity is, the fire rate factor while dual-wielding
    (`g_akimbo_weaponratefactor`) and the shot direction kept; and a
    ghost removed (`akimbo_clear`, `akimbo_player_clear` when a player is
    cleared).
  - `sv_rust_melee_possible`: `weapon_melee_possible`
    (`server/weapon/melee.qc`), whether a player may strike now.

    These are the weapons' lookups. The first five (before
    `akimbo_active` and `akimbo_weapon_rate_factor` were added) make over
    200,000 calls a minute with 16 bots: the frame goes from 2.16 to
    2.13 ms. Compared on
    `aggressor` with 16 bots, normal and akimbo: no difference.
  - `sv_rust_weapon_frame`: `weapon_frame` (`server/weapon.qc`), a
    player's weapon each frame, which acts: the plugins' hook, the switch
    (at once, or lowered and raised over `g_balance_weaponswitchdelay`;
    an akimbo ghost only to a weapon it has), a weapon lost replaced by
    the best left, then up to 5 rounds of the weapon's think and its
    scheduled `weapon_think`; firing ends the spawn shield. The items
    say whether the weapon held is low on or out of ammunition
    (`ITEM_LOW_AMMO`, `ITEM_NO_AMMO`, below `g_weapon_ammo_*_low`) unless
    ammunition is unlimited. The same cvar
    switches `weapon_action`, which asks a weapon's handler (think,
    clear, reset…) for `self`. Their speed is the QuakeC's: the work is
    in the weapons' own functions, still QuakeC.
  - `sv_rust_items`: `item_touch`, `item_give_to` and
    `item_powerup_give_to` (`server/item.qc`), pickups, which act: an
    item in a no-drop brush removed, what an item gives (the plugins'
    hook, weapon stay, `g_pickup_weapons_max`, ammunition and fuel up to
    their limits, weapons, items, powerups, health and armour, keys
    shared with the team), the sound, the switch to a better weapon, the
    item's targets, and its removal or respawn; `item_drop_to_floor`, an
    item set on the floor where it spawns; and `item_start`, a map's or
    dropped item set up (or removed: `g_pickup_items`, `g_pickup_nodrop`,
    team or free for all only), its models, sounds, respawn time
    (`g_pickup_use_wait`) and size.
  - `sv_rust_bot_aim`: `bot_aim_dir` (`server/bot/aim.qc`), the bots'
    aim, which acts: a view turned like a mouse, the skill setting its
    error, its anticipation (five chained filters), how often it
    rethinks and how fast it turns, and whether it fires. Its builtins
    are done as the server's own (`rexuiz_assets::math`), the random
    numbers drawn from the server in the QuakeC's order, and its
    arithmetic as FTEQCC compiled it (`x / 360` as `x * (1 / 360)`).
    About 2 % of a busy frame in QuakeC.
    With it, `bot_aim`: the shot led by its flight time
    (`bot_aim_shotlead`, inlined), the fire tolerance by distance and
    skill, the trajectory of a shot with gravity, and the traces that
    keep a bot from shooting through what it should not attack.
    And `bot_aim_shouldattack`: whom a bot should attack (not itself,
    its team, the harmless, the dead, the chatting, the faint). And the
    havocbot's own: `havocbot_aim` (where it and its enemy or goal are,
    and how they move, noted for its reaction time) and
    `havocbot_chooseenemy` (its enemy kept while seen, near and while
    it is healthy, else the nearest seen, once more through what is
    transparent for a bot without weapons).
  - `sv_rust_player_alpha`: `player_alpha` (`server/player.qc`), how
    visible a player is to another: observers and spectators, the dead,
    the player a spectator follows, a teammate fading near, the
    plugins' modifiers (`plugin_chain_player_alpha_mod`) and the floor
    of 0.01 for oneself and flag carriers.
  - `sv_rust_post_think`: `PlayerPostThink` (`client_post_think`,
    `server/client.qc`), the end of a client's frame: a blank name
    becomes "Empty Name", impulses go to the map vote, the player or the
    observer, then `player_post_think` and the buttons and moves that
    tell an idle client. The engine calls it directly: an entry point's
    rule runs as a call from QuakeC does. Human players and team
    spectators, whom idling can move or kick (`sv_maxidle`,
    `sv_maxidle_forcespec`), stay with the QuakeC code. It also
    switches `player_post_think` (`server/player.qc`), which the human
    players' QuakeC calls too: the body the others see following the
    player, and the keys held (`pressedkeys`).
  - `sv_rust_frame_start`: `StartFrame` (`world_frame_start`,
    `server/world.qc`), the start of each server frame: the entities
    moved by the QuakeC whose think is due, then the setups waiting,
    the creatures, the game's rules, the plugins and the bots, unless
    the players are being redirected to another server. Default `1`;
    `0` leaves it to the QuakeC.
  - `sv_rust_creature_frame`: `world_creature_frame` (`server/world.qc`),
    each creature's water and falls every frame: entering and leaving
    water, gasps and splashes, drowning, lava (`g_lava_damage_factor`,
    `g_lava_fire_factor`, `g_lava_fire_time`) and slime, and falling
    damage (`g_balance_falldamage_*`). `aggressor` has no water: rare
    cases set the water levels. Default `1`; `0` leaves it to the
    QuakeC.
  - `sv_rust_powerups`: the powerups (`server/powerup.qc`): each
    player's shield, strength, akimbo, speed and invisibility counted
    down every frame (`powerup_*_player_effects`, the last seconds heard
    by `powerup_countdown`), the shield's and strength's damage and
    force factors, speed's rate of fire and top speed, invisibility's
    alpha, and the drops at death (`powerup_player_clear`,
    `powerup_drop`). Their spawn functions stay in the QuakeC. Default
    `1`; `0` leaves them to the QuakeC.
  - `sv_rust_item_respawn`: an item's life (`server/item.qc`): shown,
    hidden or a ghost (`item_show`), back with its sound and particles
    (`item_respawn`), its respawn scheduled (`item_schedule_respawn`,
    `item_schedule_respawn_in`, `item_schedule_initial_respawn`) and its
    reset (`item_reset`), and the powerups' countdown before they come
    back with its waypoint (`item_respawn_countdown`). Default `1`; `0`
    leaves them to the QuakeC.
  - `sv_rust_item_customize`: `item_customize` and
    `item_glow_customize` (`server/item.qc`), an item as each client
    sees it: its simple or full model, a powerup's glow. Default `1`;
    `0` leaves both to the QuakeC.
  - `sv_rust_item_precache`: `item_precache`, an item's models and
    sound loaded. Default `1`; `0` leaves it to the QuakeC.
  - `sv_rust_item_team`: `item_find_team`, one item shown at random of
    each team of items, the others hidden. Default `1`; `0` leaves it to
    the QuakeC.
  - `sv_rust_powerup_init`: `powerup_init`, `powerup_precache` and
    `powerup_invincible_init`, `_strength_init`, `_akimbo_init`,
    `_speed_init` and `_invisibility_init` (`server/powerup.qc`), once a
    map: the powerups' settings, their items precached, their stats,
    their functions hooked on the plugin chains. Default `1`; `0` leaves
    them to the QuakeC.
  - `sv_rust_physics_sizes`: a player's box and eye standing and
    crouched (`physics_set_sizes`, `physics_set_view_offsets`, the size
    and eye of the crouch of `self`, as the QuakeC does), its move's
    state forgotten (`physics_clear`) and a teleport marked
    (`physics_mark_as_teleported`), in `server/physics.qc`. Default `1`;
    `0` leaves them to the QuakeC.
  - `sv_rust_player_clear`: what a player leaves behind when it dies or
    leaves (`player_clear`, `server/player.qc`): its portals, each
    weapon's state and attack time, the mode hooks' part, its waypoints,
    and a leaving player's body. Default `1`; `0` leaves it to the
    QuakeC.
  - `sv_rust_player_helpers`: small player and team helpers: whether a
    player may fire (`player_can_fire`), health regeneration and rot
    steps (`player_calc_regen`, `player_calc_rot`), what only a player
    and its spectators see (`player_real_customize`), the entity standing
    for a player (`player_entity`), the info entities' updates
    (`player_info_health_armor_update`, `player_info_spec_update`) and a
    team colour's number and colour code (`team_index`,
    `team_color_code`) and the name shown for a player (`player_name`).
    Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_score_helpers`: the score helpers of `server/score.qc`:
    the columns registered (`score_register`,
    `score_register_team_score`, `score_basics`, `score_basics_end`),
    the winners marked (`world_winners_set`, `world_winners_add`), a
    team's waiting clients spawned (`team_spawn_players`), the team note
    shown by team (`team_note_customize`), a game type's setting
    (`game_type_value`);
    a player's and a team's score fields added to and set
    (`score_player_add`, `score_player_set`, `score_touch`,
    `score_team_add_to`, `score_team_add`, `score_player_team_add`), a
    frag counted (`score_give_frag`), a player's score keeper found,
    made and removed (`score_keeper_get`, `score_attach`,
    `score_detach`), scores cleared (`score_clear`, `score_clear_all`),
    their changes sent later and sent (`score_send_delayed`,
    `score_send_delayed_think`, `score_send_entity`, `score_team_send`)
    and the players and teams ranked (`score_field_compare`,
    `score_compare_players_team`, `score_sort`,
    `score_team_comparable_value`) and whether the match is won
    (`score_winning_condition`); and a frag kept in the statistics
    database (`stat_frag_add`, `server/stat.qc`). Default `1`; `0` leaves
    them to the QuakeC.
  - `sv_rust_sound`: the sound helpers of `server/sound.qc`: a sample
    sent at a point or on an entity (`sound_to_at`, `sound_to`,
    `sound_at`), stopped (`sound_stop_to`, `sound_stop`), played to one
    player, a team or all (`sound_play2`, `sound_play2team`,
    `sound_play2all`), kept from repeating (`sound_spam`) and picked at
    random (`sound_random`, by "<base> <count>" `sound_random_by_str`); a
    player's sounds played and stopped for
    each client (`player_sound`, `player_sound_stop`,
    `server/player/sound.qc`), their samples named, cleared, copied and
    loaded (`player_sound_sample_field`,
    `player_voice_message_sample_field`, `player_sound_clear`,
    `player_sound_copy`, `player_sound_update`, `player_sound_load`, a
    sounds file read) and a voice message said
    (`player_sound_voice_message`). Default `1`; `0` leaves them to the
    QuakeC.
  - `sv_rust_footsteps`: the players' footstep sounds each frame
    (`footsteps_world_frame_start`, `server/footsteps.qc`): running on
    the ground, every 0.3 to 0.4 s, metal or none by the surface.
    Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_spawn`: where a player spawns (`server/spawn.qc`):
    `spawn_select` and `spawn_select_simple` take a `testplayerstart`,
    else a player start of the team (with team spawns) at least 100
    units from everyone, at random or, with chance `g_spawn_furthest`,
    favouring the farthest; `spawn_score`, `spawn_filter_out_of_bad_spots`
    and `spawn_weighted_point` score, filter and draw the spots, and
    `plugin_player_spawn_spot` is the default pick (`server/plugin.qh`);
    a spawn point used by a trigger takes the activator's team
    (`spawnpoint_use`), a player respawns leaving its corpse
    (`player_respawn`) at the modes' spot (`player_spawn_spot`).
    Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_trigger_logic`: the map's logic triggers
    (`server/trigger.qc`): a multiple or once trigger firing (its
    sound, its targets used, its wait or its end), used, shot, waiting
    and reset; relays, delays and counters (with their centred "more to
    go" messages); healing brushes (`trigger_heal`, at most once a
    second, up to their maximum); flip-flops, mono-flops and
    multivibrators; game start and round state relays; relays checking
    the activator's team, a chance, two cvars or a state, used for each
    player, for one target at random or along a cycle, and relays
    switching others off; kill credit and gravity zones; swamps (their
    damage and the slowing in the speed limits); door checks; state
    entities (switches, "and", "or", the activator alive) and the
    walks along the targets that join them. Default `1`; `0` leaves
    them to the QuakeC.
  - `sv_rust_trigger_impulse`: impulse triggers
    (`server/trigger_impulse.qc`): what they move (creatures alive,
    projectiles, tossed things) and for how long a frame; the push
    towards their target, the speed multiplied, or the push around
    their centre (with its falloff); their spawning and the message for
    the clients' prediction; and target pushers
    (`server/target_push.qc`), used as jump pads. Default `1`; `0`
    leaves them to the QuakeC.
  - `sv_rust_targets`: the target entities (`server/target.qc`):
    speakers used, delays, killers, teleporters used, speed changes,
    item gifts, powerup removals, centre prints and the location names
    (`target_location_nearest`). The voice scripts stay in QuakeC.
    Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_dynlights`: the dynamic lights (`server/dynlight.qc`):
    spawning, switching on and off with their model, sent only to
    clients within 2000 units. Default `1`; `0` leaves them to the
    QuakeC.
  - `sv_rust_shooters`: the shooters (`server/shooter.qc`), entities
    firing an HLAC shot, a rocket or a grenade when used, at their
    target or along their angles. Default `1`; `0` leaves them to the
    QuakeC.
  - `sv_rust_model_effects`: the lightning arcs, blasts, model
    effects and shockwaves of `server/effect.qc`. Default `1`; `0`
    leaves them to the QuakeC.
  - `sv_rust_breakables`: the breakable brushes
    (`server/func_breakable.qc`): their damage and colour, breaking
    (debris, napalm, sound, blast, particles, targets used, the broken
    model) and coming back, used or after their respawn time. Default
    `1`; `0` leaves them to the QuakeC.
  - `sv_rust_debris`: the debris of breakable things
    (`server/debris.qc`): items and weapons dropped, or models (with
    `sv_breakable_debris`) thrown, spinning and fading; their defaults
    and precaching. Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_trigger`: a map's `trigger_multiple` or `trigger_once`
    spawned (`spawnfunc_trigger_multiple`: its sound, wait, touch or
    damage) and touched (`trigger_multiple_touch`, `server/trigger.qc`): by a living
    creature not of its team (a player with the player-only flag; anyone
    with the no-creature-only flag), facing its direction if it has one,
    and really inside its brush, it fires; and a jump pad touched
    (`trigger_push_touch`, `server/trigger_push.qc`): a creature, a
    dropped weapon or a projectile thrown at its target or along its
    direction, with its flash and sound, its target's targets fired,
    the pad gone if used once; and the targets fired
    (`trigger_use_targets_ex`, `trigger_use_targets`,
    `trigger_use_targets_prevent_reuse`, `trigger_delay_think`): the
    message, the kill targets, each target's `use`, delayed or at most
    once a frame. Default `1`; `0` leaves them to the QuakeC.
    `spawnfunc_trigger_hurt`, `trigger_hurt_touch` and
    `spawnfunc_target_speaker` go with it too.
  - `sv_rust_common_helpers`: small helpers: `str_zone_ifneeded` and
    `str_unzone_ifneeded` (`common/str.qc`, a lasting string kept or
    freed unless empty), `net_invert_log_length` and `net_compress_vec`
    (`server/net.qc`, a length's 7-bit logarithmic code and a vector
    packed in 16 bits), `game_type_name` (`common/game_type.qc`, a game
    type's short name), `trace_toss` (`server/trace.qc`, a toss traced
    with the velocity and gravity scaled to the frame), `trace_hits_box`
    and `trace_hits_box_1d` (a segment through a box),
    `trigger_tracebox_hits_hurt` (a moving box through a `trigger_hurt`),
    `stdproc_remove` (a think removing its entity), `weapon_dummy_func`
    (an unused weapon slot), `net_link_entity` (`server/net.qc`, an
    entity sent to clients by its own function), `str_car` and `str_cdr`
    (`common/str.qc`, a string's first word and the rest),
    `print_to_spec` and `print_all` (`server/print.qc`, a message to a
    player and its spectators, or to everyone), `random_selection_init`
    and `random_selection_add` (`server/random.qc`, a weighted draw),
    `entity_fade_setup` (`server/entity.qc`, a fade out), and `cvar_ext`
    and `cvar_string_ext` (`server/cvar.qc`, a `g_` cvar's number or text
    read through its `force__`, profile, game and RM overrides),
    `cmd_floodcheck` (`server/cmd.qc`, more than 8 commands a frame),
    `net_write_int24`, `net_write_color`, `net_write_vector` and
    `net_ip_clean` (`server/net.qc`), and `stat_player_index_by_id` and
    `stat_player_score` (`server/stat.qc`, a player's stats looked up).
    Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_world_frame`: the world's chores each frame:
    `slowmo_update` (`server/slowmo.qc`, the `slowmo` cvar from
    `slowmo_factor` and the modes), `dlc_slowmo_update_mod`
    (`server/dlc.qc`, time stopped while DLC downloads pause the game),
    `entity_initialize_run` (`server/entity.qc`, the delayed
    initializations by priority), `func_pointparticles_think`
    (`server/func.qc`, a moved particle emitter's origin sent) and
    `world_redirection_think` (`server/world.qc`, the clients sent to
    another server or to reconnect, then the server quits). Default `1`;
    `0` leaves them to the QuakeC.
  - `sv_rust_extresponse`: the extended responses the engine received
    (`menu-server/extresponse.qc`): each frame `extresponse_update`
    passes each to `extresponse_parse`, which calls the handler
    registered for its second word (`extresponse_find_handler`). Default
    `1`; `0` leaves them to the QuakeC.
  - `sv_rust_plugin_defaults`: the default hooks of the `plugin_*` var
    functions, run when no mode or mutator chains in
    (`plugin_chain_player_think`, `plugin_chain_weapon_rate_factor`,
    `plugin_player_is_carrier` and 39 more, listed in
    `src/rules/plugin.rs`): each does nothing, returns a parameter or
    returns a constant, but they are called on every player and weapon
    frame. The two bot hooks stay in the QuakeC. Default `1`; `0` leaves
    them to the QuakeC.
  - `sv_rust_check_rules`: the match's rules checked each frame
    (`world_check_rules`, `server/world.qc`): the votes, the map vote
    once a finished map is empty, the limits (`timelimit`, `fraglimit`,
    `leadlimit`, none in warmup), the start countdown, the time left,
    overtime and sudden death, and the end of the match; and the "5
    minutes" and "1 minute" announcements (`world_check_5min_remaining`,
    `world_check_1min_remaining`), and the overtime added on a tie
    (`world_overtime`: `g_timelimit_overtimes` timed ones of
    `g_timelimit_overtime` minutes, then `g_timelimit_suddendeath`
    minutes of sudden death). The defaults of `server/plugin.qh` too:
    `plugin_winning_condition` (the match over when teams ran out of
    spawns, `world_check_rules_run_out_spawns`, else
    `score_winning_condition`) and
    `plugin_score_winning_condition_countdown` (the "3, 2, 1 frags left"
    announcements); and the votes each frame (`vote_think`,
    `server/vote.qc`, and `map_vote_think`, `server/map_vote.qc`).
    Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_weapon_clip`: a weapon's magazine cut to what its
    ammunition allows (`weapon_clip_checkmaxbullets`) and reloaded
    (`weapon_clip_reload`, `server/weapon/clip.qc`), or marked to reload
    later with the best weapon taken when the ammunition is short
    (unless `g_weapon_switch_to_empty`), and the reload's end
    (`weapon_clip_reloadandready`; the shotgun's
    `weapon_shotgun_reloadandready`, a shell at a time with
    `g_balance_shotgun_reloadtime_shell`), and a magazine set up and
    filled (`weapon_clip_setup`, `weapon_clip_reset`). Default `1`; `0`
    leaves them to the QuakeC.
  - `sv_rust_obituary`: a death's messages, frags, kill sprees, bot
    chat and announcements (first blood, kill counts, double kills,
    push frags) and its client notification (`player_obituary`,
    `server/player.qc`). Default `1`; `0` leaves it to the QuakeC.
  - `sv_rust_weapon_model`: a player's gun models spawned
    (`weapon_model_spawn`) and attached to its body
    (`weapon_model_attach_to_player`), and the model others see set again
    once a DLC brings models (`weapon_model_exterior_dlc_reset`), in
    `server/weapon/model.qc`, and a model's tag looked up with or without
    its `tag_` prefix (`weapon_gettagindex`) or attached to it
    (`weapon_setattachment`, `server/weapon.qc`), and the view weapon
    attached again after a DLC (`weapon_model_dlc_reset`). Default `1`;
    `0` leaves them to the QuakeC.
  - `sv_rust_damage_indicator`: `damage_indicator_damage_force_done`
    (`server/damage/indicator.qc`), the damage shown over a target added
    up per attacker (at most 6, `g_damageindicator_projectiles` for
    projectiles, `g_damageindicator_accumulate_interval`), and the
    indicator taken out of its target's chain once its time is over
    (`damage_indicator_remove`). Default `1`; `0` leaves them to the
    QuakeC.
  - `sv_rust_pickup_eval`: `weapon_pickupevalfunc` and
    `commodity_pickupevalfunc` (`server/item.qc`), how much a bot wants a
    weapon (by its custom weapon priorities when the
    `bot_ai_custom_weapon_priority_*` cvars are set, or the item's base
    value) or ammunition, armour and health (the share it lacks), asked
    for every item each time a bot chooses a goal. They only read, so
    `sv_rust_rules 2` compares them. Default `1`; `0` leaves them to the
    QuakeC.
  - `sv_rust_item_init`: `item_init` (`server/item.qc`), run once a map:
    the items' settings copied from their cvars (respawn times and
    jitter, pickup amounts and limits, powerups, models), the ghost
    items' alpha (0.13 for `g_ghost_items` 1 or more), and what players
    start with (health, armour, ammunition, the weapons whose
    `g_start_weapon_NAME` is on). Default `1`; `0` leaves it to the
    QuakeC.
  - `sv_rust_physics_init`: `physics_init` (`server/physics.qc`), run
    once a map: the movement's settings copied from their cvars (a `g_`
    cvar preferred to its `sv_` one), `sys_ticrate` from
    `g_physics_fixed`, the dodging hints, climbing, the side view's and
    CPM hacks' plugins, the top view's angles, and its connect and
    disconnect hooks. Default `1`; `0` leaves it to the QuakeC.
  - `sv_rust_player_init`: `player_init` (`server/player.qc`), run once
    a map: the players' settings copied from their cvars (respawning,
    health and armour over time, damage, spawning, taunts, LOD
    distances), the player's box and view heights, and the extra
    announcer and frag sounds precached. Default `1`; `0` leaves it to
    the QuakeC.
  - `sv_rust_weapon_init`: `weapon_init` (`server/weapon.qc`), run once
    a map: the weapons' common settings copied from their cvars, the
    melee animation's vectors, each weapon's own settings (its
    `WEAPON_REQUEST_CVAR_CACHE`), and the bullets set up; and
    `weapon_register_weapons` (`menu-server/weapon.qc`), each weapon
    registered with its number, function, ammunition, impulse, flags,
    bot rating and names (RocketMinsta's Flak Cannon and PryAxe in place
    of the SuperShotgun and Chainsaw). Default `1`; `0` leaves them to
    the QuakeC.
  - `sv_rust_item_spawn`: the spawn functions of the ammunition, armor,
    health and powerup items (`spawnfunc_item_rockets`, `_bullets`,
    `_cells`, `_shells`, `_armor_small` to `_large`, `_health_small` to
    `_mega`, `_strength`, `_akimbo`, `_invincible`, `_invisibility`,
    `_speed`, `server/item.qc`), run as a map spawns: the item removed
    when its kind is off, a bigger one worth no more than the smaller
    spawned as the smaller (the medium health compares the large health
    with the small one, as the QuakeC does), its amount or powerup time
    (its `count` when set), then `item_start`. The keys, the jet pack and
    the mushroom stay in QuakeC. Default `1`; `0` leaves them to the
    QuakeC.
  - `sv_rust_entity_spawn`: `entity_spawn_pre` (`server/entity.qc`),
    run for each map entity before its spawn function: Radiant's
    straight up and down angles, the `originjitter`, `anglesjitter` and
    `anglejitter` moves, the `g_spawncountmultiply_<class>` count, the
    `g_spawnreplace_`/`sv_spawnreplace_` replacement and the plugins'
    hook. An entity with a `gametypefilter`, `gametype`, `not_gametype`
    or `cvarfilter` is left to the QuakeC. Default `1`; `0` leaves it to
    the QuakeC.
  - `sv_rust_func_door`: the doors at play (`server/func.qc`):
    `func_door_trigger_touch`, `func_door_touch`, `func_door_use`,
    `func_door_fire`, `func_door_damage`, `func_door_go_up`,
    `func_door_go_down`, `func_door_hit_top`, `func_door_hit_bottom` and
    `func_door_blocked` (touched, used, fired as a chain, shot, moving,
    at an end, blocked). Their linking at the map's start
    (`func_doors_link`) goes with `sv_rust_func_move`. Default `1`; `0`
    leaves them to the QuakeC.
    The rotating doors (`func_door_rotating_*`,
    `spawnfunc_func_door_rotating`) and the secret doors
    (`func_door_secret_*`, `func_secret_*`, `spawnfunc_func_door_secret`)
    go with it too.
  - `sv_rust_func_mover`: the buttons and platforms at play
    (`server/func.qc`): `func_button_use`, `_touch`, `_damage`, `_fire`,
    `_wait`, `_return`, `_done`, `_reset`; `func_plat_center_touch`,
    `_trigger_use`, `_use`, `_go_up`, `_go_down`, `_hit_top`,
    `_hit_bottom`, `_crush`, `_reset`, `_spawn_inside_trigger`; and their spawn
    functions `spawnfunc_func_button`, `spawnfunc_func_plat`,
    `spawnfunc_func_rotating`, `spawnfunc_func_bobbing`; the trains
    (`func_train_next`, `_wait`, `_find`, `spawnfunc_func_train`)
    (`spawnfunc_func_door` goes with `sv_rust_func_door`).
    Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_jumppad`: the jump pads' throw
    (`client-server/trigger_push.qc`): `trigger_push_calculate_velocity`
    `trigger_push_velocity_calculate_velocity`; at map load
    `spawnfunc_trigger_push`, `trigger_push_init` and
    `trigger_push_findtarget`. Default `1`; `0`
    leaves them to the QuakeC.
  - `sv_rust_entity_setup`: what the map entities' spawn functions
    share: `entity_movedir_setup`, `entity_initialize`, `model_setup`,
    `func_moving_brush_init`, `func_pos_setup`,
    `func_generic_squish_setup`, `trigger_solid_brush_init`,
    `func_door_rm_hack`. Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_models`: the map models (`server/model.qc`): their
    scale, size and solidity, their levels of detail, their drop to
    the floor by spawn flags, the colours a use gives them, the
    movable ones (pushed, slowed on the ground, put back on a reset).
    `model_setup` and `model_client_send` stay under
    `sv_rust_entity_setup` and `sv_rust_send`. Default `1`; `0` leaves
    them to the QuakeC.
  - `sv_rust_world_setup`: the world's setup and teardown
    (`server/world.qc`): its static and dynamic inits, the reset of
    every entity and player on a match or round restart, the server's
    shutdown, a restored save game, the restart asked after too long a
    run, the wait for a listen server's own client. Default `1`; `0`
    leaves them to the QuakeC.
  - `sv_rust_client_setup`: the rest of the clients' life
    (`server/client.qc`): the `kill` command, the level parameters
    kept across maps, the clients' settings at the world's start, the
    checks before a connection (bans, connections per address,
    abusers), the cvars asked of a new client and the waits for its
    answer, a player named by number or name in a command, a record's
    demo marker. Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_stats`: the match statistics (`server/stat.qc`):
    with `sv_stat`, each player's name, play time, score and weapon
    accuracy kept during the match, sent as JSON to `sv_stat_url` (or
    printed with `sv_stat_debug`) when the server shuts down. Default
    `1`; `0` leaves them to the QuakeC.
  - `sv_rust_body_files`: the players' model files
    (`server/player/body.qc`): the models found, allowed and precached
    with their levels of detail, parts and sounds, the model menu
    (`cmd modelselect`), the animations read from `.animinfo` lines and
    Quake 3 `.q3animations` files. Default `1`; `0` leaves them to the
    QuakeC.
  - `sv_rust_weapon_bits`: the weapons' small pieces
    (`server/weapon/`): the standard weapons' map spawn functions, the
    axe, the Electro's and Hagar's secondary bursts, the muzzle flashes, the Nex beam's
    particles, the weapon list and the accuracy sent to clients, the
    best weapon's score column, the two-weapon mode (`g_twoweapons`).
    Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_bans`: the bans (`server/ban.qc`): the list of banned
    addresses kept in `g_banned_list`, the checks of connecting
    clients, the bans of clients and addresses, their removal, and the
    `kickban`, `ban`, `bans` and `unban` commands. The online ban lists
    (`g_ban_sync_uri`) stay in QuakeC. Default `1`; `0` leaves them to
    the QuakeC.
  - `sv_rust_cvar_setup`: the cvar setup (`server/cvar.qc`): the
    profiles and game prefixes overriding the `g_` cvars, their
    inheritance and DLCs, the override's name (`cvar_name`), the safe
    values, the temporary cvar changes undone at the next map and the
    list of changed settings shown to clients. `cvar_ext` and
    `cvar_string_ext` stay under `sv_rust_common_helpers`. Default `1`;
    `0` leaves them to the QuakeC.
  - `sv_rust_info_net`: the map's info entities (`server/info.qc`:
    `info_null`, the spawn points, locations, teleport destinations and
    intermission cameras) and the address parsing of `server/net.qc`
    (`net_ip_parse`, its IPv4 and IPv6 forms). Default
    `1`; `0` leaves them to the QuakeC.
  - `sv_rust_databases`: the key-value databases (`common/db.qc`,
    `server/db.qc`, `client-server/db.qc`): their buckets, reads,
    writes, files (`server.db`, `server-temp.db`) and key searches.
    Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_info_messages`: the information messages
    (`server/infomessages.qc`): `sv_infomessage1`, `2`, ... printed in
    turn every `sv_infomessages_interval` minutes, the turn kept across
    maps. Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_client_bits`: the client versions
    (`server/client_version.qc`: the `cv` score column, the
    `clientversion` command, the bots' version) and small pieces of the
    players' setup: `antilag_have`, `anim_parseline`, the cvar caches
    of `player_info_init`, `spawn_init` and `player_sound_init`,
    `spectator_note_update` and `spawnfunc_worldspawn`. Default `1`;
    `0` leaves them to the QuakeC.
  - `sv_rust_field_arrays`: the compiler's accessors of arrays
    (`name##GET`, `name##SET` of a global array, `name##GETFP`,
    `name##SETF` of a per-entity one): the weapons' and projectiles'
    tables, the per-shot counters (`attack_finished_for`,
    `bullets_fired`, `bullets_hit`, `actual_damage`), scores, votes,
    bans and the others. Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_weapon_spawn`: a weapon's spawn, on the map or dropped
    (`weapon_defaultspawnfunc`, `server/weapon.qc`). A map weapon that
    `g_weaponreplace_<name>` replaces by several, by an item or by an
    unknown name stays with the QuakeC. Default `1`; `0` leaves it all
    to the QuakeC.
  - `sv_rust_player_body`: the players' bodies at map load
    (`player_body_init`, `server/player/body.qc`): allowed and forced
    models per team, forced colours, brightness, models loaded; and a
    player's model (`player_body_setup_lod`: levels of detail, torso and
    head parts), the allowed models and skins
    (`player_body_model_list_allowed`, `player_body_model_allowed`,
    `player_body_allowed_skin`, `player_body_model_check`) and the
    species read from the models' text files (`player_species_setup`).
    Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_world_precache`: the sounds and models every map loads
    (`world_precache`, `server/world.qc`). Default `1`; `0` leaves it
    to the QuakeC.
  - `sv_rust_world_init`: the world's set-up at each map start
    (`world_init`, `server/world.qc`): date cvars, light styles, client
    slots, world box, every subsystem's set-up, stats, the game start
    hook. Default `1`; `0` leaves it to the QuakeC.
  - `sv_rust_marker`: the waypoint sprites (`marker_*`,
    `server/marker.qc`): their texts, health bars, fading, owners, radar
    icons, their network message and whom they are shown to, the
    players' marker impulses (30 to 39, 47, 48). Default `1`; `0` leaves
    them to the QuakeC.
  - `sv_rust_random`: the random helpers (`server/random.qc`):
    `random_2`, spreads, points in a box, the clients' shared seed, the
    shuffled queue; each draws as the QuakeC does, in its order. Default
    `1`; `0` leaves them to the QuakeC.
  - `sv_rust_helpers`: small helpers every game runs: `file_exists`,
    `math_cross`, the fades (`entity_fade_think`,
    `entity_fade_vanish_or_remove`), `entity_nearest_point_on_box`, the
    exact trigger hits (`trigger_exact_hit`, `_recurse`), `debris_throw`,
    `weapon_model_remove`, `weapon_porto_remove`,
    `weapon_ammo_item_code`, `weapon_show_list`, `item_spawnfunc_for`,
    `chat_formatmessage` (the chat's `%` escapes), `entity_drop_entities`,
    the akimbo weapons given and thrown, `weapon_thrown_think`, the
    item counters, the warp zones' stand-ins, moving out of solids,
    `target_location_find_nearest`, `colormap_palette_color`,
    `world_get_min_max`,
    the shotgun's slaps
    (`weapon_shotgun_fire2_02`, `_03`). Default `1`; `0` leaves them to
    the QuakeC.
  - `sv_rust_spawnpoint`: spawn points set up at map load
    (`spawn_relocate`): nudged off the floor, moved out of solids or
    aborted, dropped to the floor, their team kept. Default `1`; `0`
    leaves it to the QuakeC.
  - `sv_rust_client_cvars`: the settings a client sends
    (`client_cvars_parse`): its flags, weapon priorities, gun alignment,
    voice, network rates corrected on the client, its client id (made
    when missing or invalid), voice chat. Default `1`; `0` leaves them to
    the QuakeC.
  - `sv_rust_send`: projectiles (`projectile_send`), models
    (`model_client_send`), model effects (`effect_model_send`),
    teleporters and jump pads to predict (`teleport_prediction_send`,
    `trigger_push_prediction_send`), the game status line
    (`game_status_send`), warpzones (`warpzone_send`) and the score
    columns (`score_info_send`), the server's settings for a new client
    (`client_init_send`) sent to the clients' CSQC, for each
    client that sees them. Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_client_cmd`: the commands clients send
    (`SV_ParseClientCommand`): flood checks, settings, spectating and
    joining, teams, ready, map lists, records, voice messages, chat,
    names checked before the engine's commands, others refused. Default
    `1`; `0` leaves them to the QuakeC.
  - `sv_rust_vote`: the vote commands (`vote_cmd`): calling, stopping,
    master votes and logins, voting yes, no or abstaining. Default `1`;
    `0` leaves them to the QuakeC.
  - `sv_rust_map_info`: the maps' information (`map_info_*`,
    `map_is_recent`): the map files found, the filtered list and its
    sort, flags, recent maps, the cache, a map's `.mapinfo` read (and
    written when missing), its settings with their access list
    (`g_mapinfo_settemp_acl`, `#include` files). Default `1`; `0`
    leaves them to the QuakeC. Kept from Rexuiz's QuakeC: an unknown
    map name gives the next map in alphabetical order, and an access
    list's `prefix*` entry only matches as a bare `*`.
  - `sv_rust_map_vote`: the end of match map vote (`map_vote_*`):
    the maps offered (suggestions, then the map list), the votes, what
    clients are sent, the top two kept and the winner. Default `1`;
    `0` leaves it to the QuakeC.
  - `sv_rust_map_list`: the map list and the map change (`map.qc`):
    `g_maplist` kept filtered in `_g_maplist…`, the next map chosen (in
    order, at random, shuffled), recent maps, sizes, `nextmap`, the
    intermission's think. Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_map_finish`: the end of a match (`map_finish`): ranks,
    the winner announced, the intermission, the map change's delay, the
    game-over message and `sv_hook_gameend`. Default `1`; `0` leaves it
    to the QuakeC.
  - `sv_rust_client_put`: a client connecting (`ClientConnect`: its
    score, id, announce, settings asked for; `client_parms_decode`: its
    saved idle time, mute and class, the `_override_parmN` cvars),
    leaving
    (`ClientDisconnect`: its rage-quit message, scores and links dropped)
    and entering the game or
    respawning (`PutClientInServer`): team, spawn spot or observer,
    announce and scores. Default `1`; `0` leaves it to the QuakeC.
  - `sv_rust_warpzone`: the warp zones' stand-ins used while a map has
    none (`server/warpzone.qc`): a point carried through one stays put
    (`warpzone_transform_origin_stub`,
    `warpzone_untransform_origin_stub`), the entities around a point
    (`warpzone_find_radius_stub`, with `warpzone_nearest_point_on_box`),
    and a toss traced (`warpzone_trace_toss_trough_zone_stub`). Default
    `1`; `0` leaves them to the QuakeC.
  - `sv_rust_chat`: whether a chat message holds a word of
    `g_chat_forbidden_words` (`chat_message_forbidden`,
    `server/chat.qc`) and a client muted by the
    `sv_player_mute_namepattern<i>` patterns its name matches
    (`client_mute_ifneeded`, `server/client.qc`). Default `1`; `0` leaves
    them to the QuakeC.
  - `sv_rust_ready`: the ready players counted and the match restarted
    once all are (`ready_count`) and the ready nagger sent to the clients
    (`ready_nagger_send`), in `server/ready.qc`. Default `1`; `0` leaves
    them to the QuakeC.
  - `sv_rust_body`: a player's body spawned on its base
    (`player_body_spawn`), removed (`player_body_remove`), its
    animations copied (`player_body_animation_copy`) or copied to
    another
    (`player_body_copy`) and left behind as a corpse while the player
    gets a new one (`player_body_detach`), in `server/player/body.qc`,
    and a corpse's animation and dissolving (`player_corpse_think`,
    `server/player.qc`). Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_fire`: fire set on an entity and grown
    (`fire_add_damage`), its damage dealt and spread to the players it
    touches (`fire_apply_damage`), its burner entity's frame
    (`fire_burner_think`) and a fire moved to another entity
    (`fire_move`), in `server/fire.qc`. Default `1`; `0` leaves them to
    the QuakeC.
  - `sv_rust_spectator`: an observer's fly speed impulses
    (`spectator_impulse`), an observer's, spectator's or watching
    player's frame (`spectator_observer_think`, `spectator_think`,
    `spectator_player_think`), the next player spectated
    (`spectator_spectate_next`), a client made an observer
    (`spectator_observer_spawn`) and an observer joining the game
    (`spectator_to_player`), a spectator stopping to watch a player
    (`spectator_player_stop`), whether it still watches one
    (`spectator_update`) and its camera (`spectator_camera_setup`), in
    `server/spectator.qc`, an observer joining if it may
    (`client_join_allowed`, `server/client.qc`, with `g_maxplayers`). Default `1`; `0`
    leaves them to the QuakeC.
  - `sv_rust_timeout`: a player calling a timeout
    (`timeout_evaluate_timeout`) and the timeout's countdown, pause and
    end (`timeout_handler_think`) and its status line (`timeout_text`),
    in `server/timeout.qc`. Default `1`;
    `0` leaves them to the QuakeC.
  - `sv_rust_weapon_throw`: a player's weapon dropped
    (`weapon_throw`) as a new item taking its ammunition
    (`weapon_throw_new`), in `server/weapon.qc`, and whether a player at
    the weapon limit must drop one to take the weapon it stands on
    (`item_drop_required`, `server/item.qc`). Default `1`; `0` leaves
    them to the QuakeC.
  - `sv_rust_kill`: the `kill` command and team changes that kill
    (`client_team_change_kill`) and their countdown
    (`client_killindicator_think`), and the kill or move itself
    (`client_kill_now`, `client_kill_now_team_change`), in
    `server/client.qc`. Default `1`;
    `0` leaves them to the QuakeC.
  - `sv_rust_player_impulse`: a player's impulse handled
    (`player_impulse`, `server/player.qc`): weapon groups, next,
    previous, best, thrown and reloaded weapons, priority cycles, a
    weapon by number and the waypoint markers. Default `1`; `0` leaves it
    to the QuakeC.
  - `sv_rust_player_setup`: a player put at its spawn point
    (`client_put_to_spot`, `server/client.qc`), its move set up
    (`player_physics_setup`), its colours and team (`player_set_colors`,
    `player_set_team`), its damage inflictor entity
    (`player_dmg_inflictor_setup`, `player_dmg_inflictor_fix`) and the
    obituary prints
    (`player_obituary_print_all`, `player_obituary_print_center`), a
    player made an observer (`player_to_spec`) and a player spawned
    (`player_spawn`) or leaving the game (`player_leave`), in `server/player.qc`. Default `1`; `0` leaves
    them to the QuakeC.
  - `sv_rust_effects`: the casings a gun throws (`casing_spawn`,
    `server/casing.qc`) and gib splashes (`violence_gib_splash_at`,
    `violence_gib_splash`, `server/violence.qc`), shot impacts
    (`effect_impact`, `server/effect_impact.qc`) and curved particle
    trails (`effect_curveparticles`, `effect_curveparticles_end`,
    `effect_curveparticles_from_tracetoss`, `server/effect.qc`), the same
    messages byte for byte; and muzzle flashes (`weapon_flash`,
    `weapon_flash_spawn`, `weapon_flash_uzi_go`, `server/weapon/flash.qc`). Default `1`; `0`
    leaves them to the QuakeC.
  - `sv_rust_spectator_camera`: a client's view angles sent to it and
    to its spectators (`client_view_angles_set`, `server/client.qc`) and
    the cameras a mode picks for clients (`spectator_camera_adjust`,
    `spectator_camera_unadjust`, `server/spectator.qc`). Default `1`; `0`
    leaves them to the QuakeC.
  - `sv_rust_damage_handlers`: a hit stopping the player's friction a
    moment (`physics_player_damage_handle`, `server/physics.qc`) and the
    damage score (`damage_score_player_damage_handle`,
    `server/damage/score.qc`). Default `1`; `0` leaves them to the
    QuakeC.
  - `sv_rust_antilag`: lag compensation (`server/antilag.qc`):
    `antilag_begin` takes the players and the antilag chain back to
    where a person saw them when shooting (its `ping`, at most 0.4 s;
    none for bots) and keeps the shooter's `dphitcontentsmask`,
    `antilag_end` puts them back, with `antilag_takeback`,
    `antilag_restore`, `antilag_add`, `antilag_remove` and
    `antilag_lerp`, and the recording of the past origins and its
    search (`antilag_record`, `antilag_find`,
    `antilag_takebackorigin`), wiped after a teleport
    (`antilag_teleported`). Default `1`; `0` leaves them to the
    QuakeC.
  - `sv_rust_customize`: what each viewer gets of a player, asked by
    the engine for every entity and viewer each frame:
    `player_info_customize` (`server/player/info.qc`, the name over a
    player's head: teammates', and enemies' with `g_showenemynames`,
    bright when seen through walls), `player_body_base_customize` and
    `player_body_torso_customize` (`server/player/body.qc`, the body's
    visibility, its exterior model for spectators, drawn over walls)
    and `weapon_model_customize` (`server/weapon/model.qc`, the
    first-person gun, for its player or a spectator), with
    `player_body_customize` (the visible model, its guns' visibility
    and its level of detail from the viewer's
    `cl_playerdetailreduction`, `sv_loddistance1` and
    `sv_loddistance2`), `player_info_spec_customize` (who spectates
    whom, for viewers that asked) and
    `weapon_model_exterior_customize` (the gun in a player's hands).
    The lockstep
    games send no entities: rare cases call them for each kind of
    viewer. Default `1`; `0` leaves the four to the QuakeC.
  - `sv_rust_frame_end`: `EndFrame` (`world_frame_end`,
    `server/world.qc`), the end of each server frame: each real
    client's hit or typing-hit sound (a spectator's, of the player it
    watches), cleared after, and the antilag's record. Default `1`; `0`
    leaves it to the QuakeC.
  - `sv_rust_physics_status`: `physics_update_status`
    (`client-server/physics.qc`), at the start of each player move
    (`SV_PlayerPhysics`): how deep the player is in water, lava or
    slime, then the ground 1/8 unit under it (unstuck first when stuck
    in the map), a slick, a sky surface, the start of skimming, the
    speed into the ground taken off (not over a trigger or a corpse),
    and the CPMA double jump's and the no-friction timers. The same cvar
    switches `physics_unstuck` and `physics_unstuck_to`, a player stuck
    in the map moved out by its height up or down, then its width along
    y and x, or as a last hope made to crouch.
  - `sv_rust_physics_dodging`: `physics_dodging`
    (`client-server/physics.qc`), each player move: with `g_dodging`
    (frozen players with `g_dodging_frozen`), a move key tapped twice
    within 0.2 s on the ground dodges that way (`g_dodging_horiz_speed`,
    `g_dodging_up_speed`, `g_dodging_sound`), again after
    `g_dodging_delay`. Default `1`; `0` leaves it to the QuakeC.
  - `sv_rust_physics_accelerate`: the accelerations of a player's move
    (`client-server/physics.qc`): `physics_accelerate` (on the ground,
    in water, in the air: QuakeWorld's capped acceleration shared with
    an uncapped one by `accelqw`, the speed across the wished direction
    cut by a side friction), `physics_air_accelerate` (Warsow's bunny
    hopping, `g_warsowbunny_*`) and `physics_aircontrol` (CPMA's air
    control, `g_aircontrol`).
  - `sv_rust_physics_move`: `physics_move` (`client-server/physics.qc`),
    a player's move over a frame in at most 8 traces, sliding along
    what it hits: the touches, a floor taken as the ground, a ladder's
    normal, skimming, a stair's riser told from a slope, steps up
    (`sv_stepheight`, `g_steponslope`, `g_stepairslowdown`), climbing
    (`g_climb`), the crease of two planes, `g_velocity_rounding` and
    `g_overbounce`. The lockstep tests never meet a ladder (`aggressor`
    has none).
  - `sv_rust_physics_impact`: `physics_impact` (`client-server/physics.qc`),
    what a player's move hits touched: the mover's own `touch` first,
    then the entity's, with the trace's normal turned towards the
    mover; a speed the touch changed becomes the move's. Default `1`;
    `0` leaves it to the QuakeC.
  - `sv_rust_push_touch`: `push_touch` (`server/push.qc`), a player or
    pusher shoving what it walks into (`pushfactor`), or hurting it
    above `g_push_damage_speed` (`g_push_trampledamage*` when landing
    on top). Default `1`; `0` leaves it to the QuakeC.
  - `sv_rust_boxes_overlap`: `math_boxes_overlap`
    (`client-server/math.qc`), whether two boxes meet. Default `1`; `0`
    leaves it to the QuakeC.
  - `sv_rust_physics_is_flying`: `physics_is_flying`
    (`server/physics.qc`), neither on the ground nor in water (for the
    mid-air hit announces). Default `1`; `0` leaves it to the QuakeC.
  - `sv_rust_physics_abilities`: `physics_abilities_start` and
    `physics_abilities_end` (`server/physics.qc`), a physics profile's
    abilities (dodging, wall jumps, double jumps, and as in the QuakeC
    climbing from the double-jump bit) put in place for a player's move
    and taken back after. Default `1`; `0` leaves the two to the QuakeC.
  - `sv_rust_physics_jump`: a player's jumps (`client-server/physics.qc`):
    `physics_player_jump` (wall jumps `g_walljump*`, double jumps
    `g_doublejump`, CPMA's quick double jump `g_cpmdoublejump`, jumps
    not lowering or raising the speed up `g_jumpvelocity_nodecrease` and
    `g_jumpvelocity_noincrease`, the jump button let go first without
    `g_pogostick`), `physics_player_touch_wall` (the wall to jump off),
    `physics_check_water_jump` (out of the water onto a ledge) and
    `physics_check_ladder_surface` (still on a ladder). `aggressor` has
    neither water nor ladder: rare cases call the last two directly. And
    the server's jump hooks (`server/physics.qc`): the modes' jump
    velocity factor (`physics_jump_velocity_mod`) and the body's jump
    animation and voice (`physics_on_jump_hook`, `g_jump_grunt`).
  - `sv_rust_physics_frame`: around each player move (`server/physics.qc`):
    `physics_frame_begin_hook` (the plugins' hook, the view kicks
    fading, the player facing its view), `physics_max_speed_mod` (the
    top speed's mod, sent to the client when it changes),
    `physics_check_ground_hook` (landing and out-of-water sounds, no
    fall damage when jumping again), `physics_frame_end_hook` and
    `physics_triggers` (the triggers and projectiles the move went
    through, the way halved when long). An empty box or too deep a
    halving stays QuakeC, which prints it.
  - `sv_rust_physics_player`: a player's physics frame
    (`client-server/physics.qc`), `physics_player_frame` (the timers
    running down, side and top views, the plugins' hooks, dead players
    stopping, crouching, jumping, then walking, flying, swimming,
    climbing a ladder or moving in the air, the move and the view
    height lowered under a ceiling) and `physics_player`, which runs it
    in steps of 8 ms when `g_physics_fixed` is on. Default `1`; `0`
    leaves both to the QuakeC, the rules they call keeping their own
    cvars.
  - `sv_rust_physics_player_pre`: `SV_PlayerPhysics`
    (`server/physics.qc`'s `physics_player_pre`), the engine's call for
    each player's move: the teleport timer running out, the movetype
    from the match state (no move before the start or after the end, a
    plugin may hold the player) and the noclip and fly cheats, a bot's
    thinking and its keys turned for the side or top view, then the
    player loaded into the `physics_*` globals, `physics_player` run
    (the player's abilities and the no-pogostick flag applied around it)
    and the globals stored back, with a jump sound when a climb starts.
    Default `1`; `0` leaves it to the QuakeC, the rules it calls keeping
    their own cvars.
  - `sv_rust_player_think`: `player_think` (`server/player.qc`), a
    player's frame before its move: the view locked while the game is
    paused, the plugins' think and the effects; a dead player's respawn
    steps (dying, dead, respawnable once a button is pressed,
    respawning, retried once a second, with `g_forced_respawn` going
    straight to respawning) and the countdown; a living player's body
    model, weapons, regeneration and animation, the team damage running
    down (`g_teamdamage_resetspeed`), a team kill's voice to the
    teammate who pushed, and the automatic taunts (`sv_taunt`,
    `sv_autotaunt`) to the players who want them. Default `1`; `0`
    leaves it to the QuakeC, the rules it calls keeping their own cvars.
  - `sv_rust_pre_think`: `PlayerPreThink` (`server/client.qc`'s
    `client_pre_think`), the engine's call for each client before its
    move: the hook and use buttons swapped for the players who want it
    (`g_buttons_hookuse_swap`), the start time and lead limit the HUD
    shows (minus the warmup's end or time limit during warmup), a
    blocked spectator dropped, nothing more during the intermission,
    the time played counted, the zoom and observer bits of
    `spectatee_status`, then the think of a player, an observer or a
    spectator. Default `1`; `0` leaves it to the QuakeC, the rules it
    calls keeping their own cvars.
  - `sv_rust_body_animation`: `player_body_animation`
    (`server/player/body.qc`), each frame of a player's body: its
    weapon's idle animation, nothing for a dead or gibbed body, the
    body's animation run on, nothing more while dead, the body's weapon
    standing, then (unless an animation holds the body) the jump, crouch
    or move animation from the keys. Default `1`; `0` leaves it to the
    QuakeC.
  - `sv_rust_body_model_setup`: `player_body_model_setup`
    (`server/player/body.qc`), each frame of a living player: the
    forced colour (`g_player_forcecolor` and its per-team settings), a
    new player model checked and loaded and a new skin, the species and
    hat set up again when either changed, the colours a plugin may
    change, then the body's and its weapons' skin, colour map and colour
    (the team's times `g_player_brightness`). Default `1`; `0` leaves it
    to the QuakeC, the rules it calls keeping their own cvars.
  - `sv_rust_body_animation_set`: `player_body_animation_set`
    (`server/player/body.qc`), a player's animation (shifted while
    akimbo) set on its body, or on its torso and legs as asked when the
    model has a separate torso. Default `1`; `0` leaves it to the QuakeC.
  - `sv_rust_anim_set`: `anim_set` (`server/anim.qc`), an entity's
    animation set from its first frame, the same one again only when
    restarted. Default `1`; `0` leaves it to the QuakeC.
  - `sv_rust_anim_update`: `anim_update` (`server/anim.qc`), an
    entity's animation run on to the time, a looping one starting
    again. Default `1`; `0` leaves it to the QuakeC.
  - `sv_rust_player_effects`: `player_effects` (`server/player.qc`),
    each frame of a living player: burning, the plugins' effects, full
    bright (`g_fullbrightplayers`) and the spawn shield's glow shown on
    the body and its weapons, the body leaning with the view's pitch
    (`g_player_body_pitch_maxangle`), the teleport bit kept. Default
    `1`; `0` leaves it to the QuakeC, the rules it calls keeping their
    own cvars.
  - `sv_rust_respawn_countdown`: `player_respawn_countdown`
    (`server/player.qc`), a dead player's whole seconds left before
    respawning, each announced once. Default `1`; `0` leaves it to the
    QuakeC.
  - `sv_rust_akimbo_weapon_frame`: `akimbo_weapon_frame`
    (`server/akimbo.qc`), each frame of a living player: its akimbo
    ghosts take its state and run their weapon's frame when it has a
    second (third) one of its weapon, else are hidden. Default `1`; `0`
    leaves it to the QuakeC, the rules it calls keeping their own cvars.
  - `sv_rust_weapon_thinkf`: `weapon_thinkf` (`server/weapon.qc`), a
    weapon's next step (firing, reloading, switching): its frame's
    animation or morphs, the step's function after its time scaled by
    the rate factor, the body's attack animation. Default `1`; `0`
    leaves it to the QuakeC.
  - `sv_rust_weapon_ammo`: `weapon_ammo_check` and
    `weapon_ammo_check_secondary` (`server/weapon.qc`), whether a player
    has a weapon's ammunition (none, low, enough; for one attack). They
    only read the game, so `sv_rust_rules 2` compares them call by call.
    Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_weapon_prepareattack`: `weapon_prepareattack`
    (`server/weapon.qc`), before every attack: whether the player may
    attack now (time, weapon state, switching, pause, ammunition), then
    the weapon marked in use and its next attack time pushed; without
    the ammunition, a switch to the best weapon. Default `1`; `0` leaves
    it to the QuakeC.
  - `sv_rust_weapon_shotdir`: `weapon_setup_shotdir`
    (`server/weapon.qc`), before every shot: where it starts (kept out
    of walls) and goes, the recoil (`g_recoil_extra`'s spread and kick,
    else a plain kick), the weapon's sound, the accuracy stats. Default
    `1`; `0` leaves it to the QuakeC.
  - `sv_rust_weapon_model_think`: `weapon_model_think`
    (`server/weapon/model.qc`), each frame of each player's first-person
    gun: set up again for a new weapon (models, animations, the shot,
    casing and muzzle places from its tags), coloured and faded as its
    owner, lowered while switching, else moved along its morphs (with
    `sv_qcweaponanimation` or a melee frame). Default `1`; `0` leaves it
    to the QuakeC.
  - `sv_rust_weapon_model_exterior`: `weapon_model_exterior_think`
    (`server/weapon/model.qc`), each frame of each player's gun as the
    others see it: set up again when the weapon, body or death state
    changes, coloured as its owner, turned for melee attacks
    (`sv_qcanimation_melee_exterior`). Default `1`; `0` leaves it to the
    QuakeC.
  - `sv_rust_bullet`: `bullet` (`server/bullet.qc`), every shotgun
    pellet, machine gun and rifle bullet: a projectile, or with
    `bullet_hit_scan` a trace along its whole flight (through warpzones,
    walls it can leave and bodies), hitting what it meets. Default `1`;
    `0` leaves it to the QuakeC.
  - `sv_rust_projectile_setup`: `projectile_setup`
    (`server/projectile.qc`), every projectile as it is fired: its
    movement (falling with a gravity), its start (kept out of walls
    between its owner and the gun), damage, force and the bots'
    dodging. Default `1`; `0` leaves it to the QuakeC.
  - `sv_rust_bullet_hit`: `bullet_hit` (`server/bullet.qc`), a bullet
    meeting something: damage by the energy it has left, the accuracy
    stats, the headshot and "awesome" announcements, the impact effect
    on a wall. Default `1`; `0` leaves it to the QuakeC.
  - `sv_rust_bullet_leave_solid`: `bullet_leave_solid` and
    `bullet_leave_solid_think` (`server/bullet.qc`), a bullet going
    through a wall or a body as far as its energy takes it
    (`g_ballistics_mindistance`), then on with the speed it has left.
    Default `1`; `0` leaves both to the QuakeC.
  - `sv_rust_projectile`: `projectile` (`server/projectile.qc`), a new
    projectile entity: its owner, size, network link, who sees it
    (`entity_per_player_entities`), what it hits; and
    `projectile_set_size` (`client-server/projectile.qc`), its size from
    its type's packed sizes. Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_teleport`: `teleport_origin_set` (`server/teleport.qc`),
    an entity moved by a teleporter and everything told: its antilag
    past, the modes, its physics, the clients' teleport bit, projectiles
    and the bots; the teleport bit flipped (`teleport_bit_set`); a
    teleporter touched (`teleport_touch`): who it takes, its destination
    (drawn among its targets), the speed kept; and the move itself
    (`teleport`): sound and flashes, the view turned, telefrags, the
    pusher; and the telefrags (`teleport_death`). Default `1`; `0`
    leaves them to the QuakeC.
    `teleport_setup` and `teleport_findtarget` (at map load) go with
    it too.
  - `sv_rust_portal`: a player's portals removed (`portal_clear_all`,
    `portal_clear_all_later` and their `_portals_only` halves,
    `server/portal.qc`). Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_game_status`: the game's status line (`game_status_set`,
    `server/game/status.qc`): sent to the clients for a while, or
    printed big to everyone on RM servers, and gone when it times out
    (`GameStatus_Think`). Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_func_move`: the map movers (`server/func.qc`): a bobbing
    platform's speed along its sine wave (`func_bobbing_controller_think`),
    and the move shared by doors, plats and trains (`func_calc_move`,
    `func_calc_move_done`): the speed to reach a point and an angle, the
    riders carried to the exact end, then what follows. Default `1`; `0`
    leaves them to the QuakeC.
  - `sv_rust_client_helpers`: small client helpers: spectators kicked
    when they are not allowed (`client_check_spectator_block`), the
    third-person view (`thirdview_set`, `thirdview_send`), the commands
    and cvar requests sent to a client (`client_send_stuff`,
    `client_fix_cvars`, `client_cvars_request_send`), the settings
    entity (`client_init_spawn`), the spectators' note
    (`spectator_init`, `spectator_player_start`), client ids checked
    (`client_id_is_valid`), cvar texts freed (`client_cvars_free`) and
    the body's model forgotten (`player_body_reset`,
    `player_body_dlc_reset`). Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_print`: messages to the clients: a HUD message with its
    arguments (`print_to`, `server/print.qc`), the announcer for a
    player and who watches it (`announce_force`, `announce`), a
    kill-feed line (`notification`), chat from the server
    (`chat_print`) and a command's answer (`cmd_print_to`). Default
    `1`; `0` leaves them to the QuakeC.
  - `sv_rust_warmup_rules`: the warmup ended once its limit passes
    (`warmup_server_frame`, `server/warmup.qc`) and a player equipped
    for it (`warmup_player_equip_handle`). Default `1`; `0` leaves them
    to the QuakeC.
  - `sv_rust_physics_send`: the physics settings and state sent to
    each client (`physics_send`, `server/physics.qc`): the movement
    cvars and switches, the sizes, the position, velocity and flagged
    values. Default `1`; `0` leaves it to the QuakeC.
  - `sv_rust_physics_server`: the rest of `server/physics.qc`: the sky
    and no-drop damage (`physics_step_on_sky`, `physics_in_nodrop`),
    the client's physics entity (`physics_client_connect_real`,
    `physics_client_disconnect_real`, `physics_sync`),
    `physics_cvar`, the side view's alpha
    (`physics_sideview_player_alpha_mod`) and climbing's weapon switch
    rule (`physics_weapon_switch_mod`, `physics_climb_init`). Default
    `1`; `0` leaves them to the QuakeC.
  - `sv_rust_team`: the team a player joins (`team_join_best`,
    `server/team.qc`): its own if it plays, else the smallest
    (`team_find_smallest`: fewest players, bots counting less for
    humans when they would leave, then the lowest score, then at
    random); the allowed teams (`team_teams_set_allowed`,
    `team_teams_set_count`), the team names and colours
    (`team_name`, `team_colored_name`, `team_color_name`,
    `team_name_by_no`, `team_color`, `team_colormod`,
    `team_from_index`), the unbalanced-teams note (`team_note_think`,
    `team_note_message`, `team_note_remove`, `team_note_reset`), the
    balance check that shows it or moves players (`team_balance_audit`,
    `team_shuffle_player_out`: random, best or worst scoring by
    `g_balance_teams_movetype`, a bot first),
    a player's move to another team, refused when it would unbalance
    them (`team_change`), and a client's colour change
    (`SV_ChangeTeam`). Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_projectile_no_impact`: `projectile_no_impact_check`
    (`server/projectile.qc`), whether a projectile's touch is not a real
    impact (the sky). Default `1`; `0` leaves it to the QuakeC.
  - `sv_rust_bullet_touch`: `bullet_touch` (`server/bullet.qc`), a
    bullet projectile touching something: the hit, then on through when
    it can. Default `1`; `0` leaves it to the QuakeC.
  - `sv_rust_weapon_shotgun_attack`: `weapon_shotgun_attack` and
    `weapon_shotgun_attack2` (`server/weapon/shotgun.qc`), the shotgun's
    primary and secondary attacks: the magazine
    (`g_balance_shotgun_magazinecapacity`), the pellets, the shells
    spent (the secondary checks and takes them first), the muzzle flash
    and the casing. Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_bullet_begin`: `bullet_begin` and `bullet_end`
    (`server/bullet.qc`), around a weapon's bullets: traced at once
    (`g_antilag_bullets`) with the players moved back by the shooter's
    latency, then put back, and `bullet_trace_callback`, the trail of
    each piece of a traced bullet's path (from its origin carried
    through a warp zone after one). Default `1`; `0` leaves them to the
    QuakeC.
  - `sv_rust_weapon_uzi_attack`: `weapon_uzi_attack`
    (`server/weapon/uzi.qc`), one machine gun bullet: the nails spent,
    the magazine (`g_balance_uzi_magazinecapacity`), the cooldown, the
    first or a sustained bullet of a burst, the muzzle flash and the
    casing; and `weapon_uzi_fire1_02`, its sustained fire frame. Default
    `1`; `0` leaves them to the QuakeC.
  - `sv_rust_weapon_laser_attack`: `weapon_laser_attack`
    (`server/weapon/laser.qc`), a laser shot: aimed up by its
    `shotangle`, the recoil, the muzzle flash and the bolt. Default `1`;
    `0` leaves it to the QuakeC.
  - `sv_rust_laser_projectile`: `laser_projectile` (`server/laser.qc`),
    a laser bolt (RocketMinsta's exploding one too). Default `1`; `0`
    leaves it to the QuakeC.
  - `sv_rust_projectile_explode`: `projectile_touch_explode` and
    `projectile_explode` (`server/projectile.qc`), most projectiles
    touching something and exploding: the blast, then removed. Default
    `1`; `0` leaves both to the QuakeC.
  - `sv_rust_weapon_rocketlauncher_attack`: `weapon_rocketlauncher_attack`
    (`server/weapon/rocketlauncher.qc`), a rocket fired: the ammunition,
    the flash and recoil, the rocket (guided, detonated, shot down),
    pushed ahead with `g_balance_rocketlauncher_premove`. Default `1`;
    `0` leaves it to the QuakeC.
  - `sv_rust_weapon_rocketlauncher_touch`: `weapon_rocketlauncher_touch`,
    `weapon_rocketlauncher_explode`, `weapon_rocketlauncher_unregister`
    and `weapon_rocketlauncher_damage` (`server/weapon/rocketlauncher.qc`),
    a rocket hitting something (an "AirShot" for an enemy in the air),
    exploding, no longer its owner's last rocket once removed, and shot
    down. Default `1`; `0` leaves the four to the QuakeC.
  - `sv_rust_weapon_rocketlauncher_think`: `weapon_rocketlauncher_think`
    (`server/weapon/rocketlauncher.qc`), a rocket's every frame: its end
    of life, its acceleration, its guiding toward its owner's aim
    (`weapon_rocketlauncher_rocket_steerto`, the turn) and its detonation
    asked for later (`weapon_rocketlauncher_remote_explode`). Default `1`;
    `0` leaves the three to the QuakeC.
  - `sv_rust_weapon_grenadelauncher_attack`: `weapon_grenadelauncher_attack`
    and `weapon_grenadelauncher_attack2` (`server/weapon/grenadelauncher.qc`),
    the mortar's grenades (bouncing or not, raised, shot down), and
    `projectile_think2use` (`server/projectile.qc`), a grenade's fuse.
    Default `1`; `0` leaves the three to the QuakeC.
  - `sv_rust_weapon_grenadelauncher_touch`: `weapon_grenadelauncher_touch1`,
    `weapon_grenadelauncher_touch2`, `weapon_grenadelauncher_explode` and
    `weapon_grenadelauncher_damage` (`server/weapon/grenadelauncher.qc`),
    a grenade touching something (exploding, or bouncing), exploding (an
    "AirShot" for an enemy in the air) and shot down. Default `1`; `0`
    leaves the four to the QuakeC.
  - `sv_rust_weapon_electro_attack`: `weapon_electro_attack` and
    `weapon_electro_attack2` (`server/weapon/electro.qc`), the electro's
    beam bolt and its bouncing ball (spread at random, shot down, for
    combos). Default `1`; `0` leaves both to the QuakeC.
  - `sv_rust_weapon_hlac_attack`: `weapon_hlac_attack`,
    `weapon_hlac_attack2`, `weapon_hlac_attack2f` and
    `weapon_hlack_fire1_02` (`server/weapon/hlac.qc`), the HLAC's bolts
    (their spread growing with the burst), its secondary's volley and
    the burst going on. Default `1`; `0` leaves the four to the QuakeC.
  - `sv_rust_weapon_campingrifle_attack`: `weapon_campingrifle_fire`,
    `weapon_campingrifle_attack` and `weapon_campingrifle_attack2`
    (`server/weapon/campingrifle.qc`), the rifle's bullets (from the eye
    when zoomed in). As in the program, both use the primary's gravity.
    Default `1`; `0` leaves the three to the QuakeC.
  - `sv_rust_weapon_fireball`: the fireball's functions
    (`server/weapon/fireball.qc`) but its think: the fire mines (their
    lasers, set on fire what they touch, hot once away from their
    owner), the fireball (its four barrels' charge, its lasers, its
    blast hurting what sees it, shot down). Default `1`; `0` leaves them
    to the QuakeC.
  - `sv_rust_weapon_melee`: `weapon_melee_attack`,
    `weapon_melee_attack_think`, `weapon_melee_attack_check` and
    `weapon_melee_ready` (`server/weapon/melee.qc`), a melee strike or
    kick (`g_balance_melee`): its ticks tracing ahead of the player and
    hurting what they hit. Default `1`; `0` leaves the four to the
    QuakeC.
  - `sv_rust_hook`: the grappling hook (`server/hook.qc`): thrown with
    the hook button (`g_grappling_hook` or the `hook` ability) or the
    hook weapon, caught and followed, hurting what it holds
    (`g_balance_grapplehook_damage`), shot down, sent to the clients,
    taken back. Default `1`; `0` leaves its `hook_*` functions to the
    QuakeC.
  - `sv_rust_hook_physics`: `physics_hook`, `hook_get`,
    `hook_pull_aiment`, `hook_physics_pre` and `hook_physics_post`
    (`client-server/physics/hook.qc`, `server/hook.qc`): the rope's pull
    on the player (`g_grappling_hook_tarzan` and the
    `g_balance_grapplehook_*` settings). Default `1`; `0` leaves the
    five to the QuakeC.
  - `sv_rust_hook_init`: `hook_init`, `hook_init_common`,
    `physics_hook_enable` and `hook_ability_init` (`server/hook.qc`):
    the hook's settings at each map's start, the `hook` ability, and the
    hook's set up (its pull on the moves, its sender, its precaches, its
    plugin chains). Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_weapon_hook`: `weapon_hook_attack2`, `weapon_hook_touch2`,
    `weapon_hook_explode2` and `weapon_hook_explode_think`
    (`server/weapon/hook.qc`): the hook weapon's gravity bomb
    (`g_balance_hook_secondary_*`), thrown up, going off, its blasts
    weakening over `_duration`. Default `1`; `0` leaves the four to the
    QuakeC. The weapon's think (`weapon_hook`) goes with the other
    weapons' under `sv_rust_weapon_think`.
  - `sv_rust_weapon_tuba`: `weapon_tuba_note` and `weapon_tuba_attack`
    (`server/weapon/tuba.qc`): the note picked by the keys, crouch,
    jump, the attack and the tuba's key, played and hurting around the
    player. Default `1`; `0` leaves both to the QuakeC.
  - `sv_rust_weapon_porto`: the port-o-launch's shots
    (`server/weapon/porto.qc`): shot from the eye, bouncing off slick
    walls and player clips, making the in- and out-portals or failing,
    their indicator sent. Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_weapon_electro_combo`: `weapon_electro_combo_prepare`,
    `weapon_electro_trigger_combo`, `weapon_electro_explode`,
    `weapon_electro_explode_combo`, `weapon_electro_touch`,
    `weapon_electro_touch_explode` and `weapon_electro_damage`
    (`server/weapon/electro.qc`): the electro's bolts and balls touching,
    bouncing, exploding, shot down, and the balls set off as combos.
    Default `1`; `0` leaves the seven to the QuakeC.
  - `sv_rust_weapon_hagar_attack`: `weapon_hagar_attack` and
    `weapon_hagar_attack2` (`server/weapon/hagar.qc`), the hagar's
    rockets (spread at random; the secondary ones sticky or bouncing).
    Default `1`; `0` leaves both to the QuakeC.
  - `sv_rust_weapon_hagar_touch`: `weapon_hagar_touch2`,
    `weapon_hagar_touch_stick` and `weapon_hagar_sticked_think`
    (`server/weapon/hagar.qc`), a secondary hagar rocket bouncing once,
    or stuck and watching for someone near. Default `1`; `0` leaves the
    three to the QuakeC.
  - `sv_rust_bullet_railgun`: `bullet_railgun` and
    `bullet_exponential_falloff` (`server/bullet.qc`), a rail shot through
    everything up to a wall, its damage and force lowered with the
    distance. Default `1`; `0` leaves both to the QuakeC.
  - `sv_rust_weapon_nex_attack`: `weapon_nex_attack`
    (`server/weapon/nex.qc`), a nex shot: the rail, the headshot,
    "Amazing" and "Impressive" announcements, the burnt wall, the beam,
    the cells; and `weapon_nex_whoosh`, the beam's whoosh near the real
    clients it passes. Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_weapon_crylink_attack`: `weapon_crylink_attack`,
    `weapon_crylink_attack2` and `weapon_crylink_velocity_change`
    (`server/weapon/crylink.qc`), the crylink's star and line of linked
    bolts, turned straight after their spread time. Default `1`; `0`
    leaves the three to the QuakeC.
  - `sv_rust_weapon_crylink_touch`: `weapon_crylink_touch`,
    `weapon_crylink_projectile_link_explode` and
    `weapon_crylink_projectile_link_remove`, a crylink bolt bouncing or
    exploding, with all its ring when the `link_explode` settings ask.
    Default `1`; `0` leaves the three to the QuakeC.
  - `sv_rust_projectile_update`: `projectile_update`,
    `projectile_update_angles`, `projectile_update_with_type`,
    `projectile_update_next_frame`, `projectile_update_think` and
    `projectile_update_after_teleport` (`server/projectile.qc`), a
    projectile's origin, angles or kind sent again to the clients, now,
    at the next frame or after a teleporter. Default `1`; `0` leaves the
    six to the QuakeC.
  - `sv_rust_weapon_setup_projectile_velocity`:
    `weapon_setup_projectile_velocity` and
    `weapon_calculate_projectile_velocity` (`server/weapon.qc`), a
    missile's launch speed with its shooter's, by
    `g_projectiles_newton_style`, and gravity for a tossed one. Default
    `1`; `0` leaves both to the QuakeC.
  - `sv_rust_weapon_score`: `weapon_score_fires` and `weapon_score_hits`
    (`server/weapon/score.qc`), each weapon's shots and hits counted for
    its accuracy, and the best-weapon score. Default `1`; `0` leaves both
    to the QuakeC.
  - `sv_rust_weapon_think`: the think request (`WEAPON_REQUEST_THINK`,
    every frame) of `weapon_laser`, `weapon_shotgun`, `weapon_uzi`,
    `weapon_grenadelauncher`, `weapon_electro`, `weapon_crylink`,
    `weapon_nex`, `weapon_hagar`, `weapon_rocketlauncher`,
    `weapon_hlac`, `weapon_campingrifle`, `weapon_fireball`,
    `weapon_hook`, `weapon_tuba` and `weapon_porto`
    (`server/weapon/*.qc`): the buttons, the refire, the
    magazines, the rocket detonation, the hook's fuel; with most of their
    other requests (setups, death messages, resets). The bots' aim, the
    precaches and the cvar caches stay in the QuakeC. Default `1`; `0`
    leaves them to the QuakeC.
  - `sv_rust_projectile_check`: `projectile_check`
    (`server/projectile.qc`), each frame: every projectile that moved
    sent again to the clients, one stuck to something sending its
    angles, and falling once what it stuck to is gone. Default `1`; `0`
    leaves it to the QuakeC.
  - `sv_rust_projectile_premove`: `projectile_premove`
    (`server/projectile.qc`), a new projectile moved ahead by its
    weapon's `premove` time, kept out of walls. Default `1`; `0` leaves
    it to the QuakeC.
  - `sv_rust_weapon_ready`: `weapon_ready` (`server/weapon.qc`), a
    weapon back to idle. Default `1`; `0` leaves it to the QuakeC.
  - `sv_rust_weapon_rate_factor`: `weapon_rate_factor` and
    `weapon_rate_factor_for` (`server/weapon.qc`), how much longer than
    its time a weapon waits between shots (`1 / g_weaponratefactor`,
    times the plugins'; 0 when `g_weaponratefactor` is 0, as QuakeC
    divides). Default `1`; `0` leaves both to the QuakeC.
  - `sv_rust_weapon_switch`: `weapon_switch` and `weapon_switch_force`
    (`server/weapon.qc`), a player switching weapon when carried, the
    previous one kept for the "last weapon" key. Default `1`; `0` leaves
    both to the QuakeC.
  - `sv_rust_weapon_shake`: `weapon_shake` (`server/weapon.qc`), a shot's
    random kick on the view. Default `1`; `0` leaves it to the QuakeC.
  - `sv_rust_projectile_stick`: `projectile_stick`
    (`server/projectile.qc`), a projectile stuck to what it hit (the
    hagar's sticky rockets, the nadgets), following it, or in place on
    the world. Default `1`; `0` leaves it to the QuakeC.
  - `sv_rust_weapon_setup`: `weapon_setup`, `weapon_clear` and
    `weapon_give` (`server/weapon.qc`), a player's weapon set up when
    taken (its ammunition shown, its model, its own setup), cleared, or
    added to what the player carries ("You got the ..."). Default `1`;
    `0` leaves the three to the QuakeC.
  - `sv_rust_weapon_throwable`: `weapon_throwable` (`server/weapon.qc`),
    whether a weapon may be thrown (not a start weapon with unlimited
    ammunition, nor one that takes none). Default `1`; `0` leaves it to
    the QuakeC.
  - `sv_rust_weapon_carried`: `weapon_carried` (`server/weapon.qc`),
    whether a player holds a weapon, and with the ammunition to fire it;
    a person asking is told why not (no ammunition, not picked up, not
    in this map). Default `1`; `0` leaves it to the QuakeC.
  - `sv_rust_weapon_shotorg`: `weapon_shotorg_adjust`,
    `weapon_shotorg_adjustfromclient` and `weapon_attach_to_shotorg`
    (`server/weapon.qc`), where a shot starts (moved for akimbo ghosts,
    `g_shootfromeye`, `g_shootfromcenter` and the player's
    `cl_gunalign`) and the muzzle flash put on the gun. Default `1`; `0`
    leaves the three to the QuakeC.
  - `sv_rust_weapon_cycle`: `weaypon_cycle_get` (so spelled) and
    `weapon_best` (`server/weapon.qc`), the weapon a player's next,
    previous or best switch picks from a priority list, and the
    complaint about one that can't be used. Default `1`; `0` leaves the
    two to the QuakeC.
  - `sv_rust_player_info`: `player_info_attach`, a player's info
    entity created and linked, and `player_info_detach`, removed; `player_info_spec_message`, the list of
    spectators shown to a watched player and its spectators;
    `player_info_think`
    (`server/player/info.qc`), each frame the info entity the clients
    get of a player (for radars and team overlays) following its
    player's body: position, yaw, height, health and armour, each part
    flagged for sending when it changes; and `player_info_send`, that
    entity sent to a client (its health and armour only to those the
    modes allow). Default `1`; `0` leaves them to the QuakeC.
  - `sv_rust_chat_bubble`: `chat_bubble_think` (`server/chat.qc`), the
    bubble over a player typing: shown above its head, hidden, or
    removed once the player left or changed bodies; and the bubble
    spawned (`chat_bubble_spawn`). Default `1`; `0` leaves them to the
    QuakeC.
  - `sv_rust_fire_effect`: `fire_is_burning` and `fire_apply_effect`
    (`server/fire.qc`), whether an entity burns and its flames. Default
    `1`; `0` leaves the two to the QuakeC.
  - `sv_rust_melee_think`: `weapon_melee_player_think`
    (`server/weapon/melee.qc`), a melee attack tried from the hook or
    use button (`g_balance_melee_button_hook`,
    `g_balance_melee_button_use`) after a player's think. Default `1`;
    `0` leaves it to the QuakeC.
  - `sv_rust_winners_clear`: `world_winners_clear` (`server/world.qc`),
    no client marked a winner before the winners are found. Default
    `1`; `0` leaves it to the QuakeC.
  - `sv_rust_score_strings`: `score_player_string` (`server/score.qc`),
    a player's scores as a status string (the fields' labels for the
    world), which `score_winning_condition_helper` makes every frame for
    the server and each client. The fields' order is
    `rexuiz_game::score::status_part`; the strings are made by the same
    builtins in the same order, the score arrays read directly. The
    helper goes from 78 to 37 ms over 1200 busy frames. And
    `score_log_label`, a score's label in the match log (`<` when lower
    is better; its sort-priority marks never show, as the QuakeC tests
    `fl & (MASK == PRIMARY)`).

  The damage indicators (`rm_damage_indicator`,
  `rm_damage_received_indicator`) stay QuakeC: they only send messages
  to human players, which the lockstep games of bots cannot check.
- `rust_rules` lists the rules with their mode and their counts since
  the map started: calls, results Rust gave, differences, calls without
  a Rust result.

Each rule is checked against Rexuiz's own `progs.dat` by ignored tests:
the same bits for 1,530 argument sets of `player_calc_rot_regen`, every
pair of 3 entities in and out of team games (`-0.0` included) for
`team_is_different_teams`, the weapons' lookups over weapon numbers
(fractions, both ends, NaN, infinities), akimbo chains and settings,
and 600 cases of buffs, death types (weapons,
splash, nadgets, the special ones) and damage for the Tenacity. And in
play, compared on `aggressor` with 3 bots: no difference.

The game as a whole is checked in lockstep
(`rust_rules_keep_games_identical`, ignored): two servers play the same
games of `aggressor` with 4 bots, one with every rule in QuakeC, the
other in Rust: 30 s in RocketMinsta mode with buffs, 60 s of team
deathmatch with friendly fire mirrored back, 15 s of minstagib (whose
plugin hooks change health and armour), 15 s where health rots
below 0, so that players die of it, and 30 s of akimbo with weapons
switched at once, the laser on secondary fire and spawn shields, and
two of 30 s with weapons that stay (for their ammunition, or not), at
most 2 weapons, powerups added up and weapons' ammunition limited,
and two of 15 s for the bots' aim: low skill in a side view, and from
the top. Every frame must end with the same
entity fields and globals, bit for bit (the functions' own
slots, the temporaries and the arguments aside, which a function done
in Rust leaves alone; strings count by their text, hashed, as the
game compares them: a `strzone`d string's handle is only the next one); the server's random numbers have a fixed seed, so the games are
the same. A difference names the frame and the fields: a rule made to
add 0.5 to its result shows at frame 48, `entity 1.health` 150 against
150.5. The rules that change the game's state are checked this way. What bots do not bring
about is called in both games by
`rust_damage_keeps_games_identical_in_rare_cases`, the view kicking
all along: `kill`, a team change, an independent player, a stealthy one
uncloaked, a cloaked one protected, a plasma lock, an Adept's
Powershield, the buffs' effects, a Medic's heal, a Reaper's kill, a
corpse shot until it gibs, damage shown at
its inflictor (and a wrong one), a fall
credited to the last pusher, a team change put off until death, blasts
reaching far (a player's own, from eyes above his box), without impact
effect and with a direct hit, and one within another; the laser
firing on secondary fire through the weapons' plugin hook, and players
left without their weapon; pickups: powerups started and added up, fuel,
negative ammunition counted as infinite, a key shared with the others
and one already held, an item's targets, the switch to a better weapon,
weapon stay for ammunition and as akimbo, a full hand taking akimbo, an
item respawning among its team, a dropped one, a weapon that stays,
and items in a no-drop brush; bots without skill aiming at far
targets, firing by chance; a shot of no speed, one out of reach, and
one blocked ahead; how visible an observer, a spectator, the dead, a
teammate near and an invisible player are, and through the eyes of the
one followed; a bot facing a teammate too faint to attack; a bot and
its enemy in water; a blank name and a one-letter one; an impulse for
a player, for the map vote and for an observer; a weapon low on
ammunition, out of it, and out of it but unlimited. Each call's
return value is compared too. Only the lemmings' explosion (`kill` in a
body), the frag sound (for human attackers) and an akimbo ghost refused
a weapon are left out.

## The world

- **Console** (`console.rs`): the cvars, with the engine's own 444 at
  their defaults (`engine_cvars.rs`, from DarkPlacesRM's server sources),
  aliases, `$` expansion, `exec` and `wait`. `Server::new` runs
  `quake.rc` and what it executes, as Rexuiz's dedicated server does;
  the client-only commands of the configs (key bindings) are skipped.
- **Built-ins** (`builtins.rs`): the 180 Rexuiz calls, with DarkPlacesRM's
  results, rounding and warnings. `checkpvs` (the bots' sight) and
  `checkclient` use the map's PVS. Model surfaces
  ([`surfaces.rs`](src/surfaces.rs): `getsurfacenumpoints`,
  `getsurfacepoint`, `getsurfacetexture`, `getsurfacenumtriangles`,
  `getsurfacetriangle`) are a brush entity's BSP faces, its points
  placed by the entity's origin, angles and scale: Rexuiz's warp zones
  find their DLC and their plane with them. A patch is tessellated as
  the viewer draws it, which can count differently from the engine;
  other models have no surfaces (the server code asks none).
  Files the program writes (`fopen` to append or write) go to `data/NAME`
  in the user game folder (the last `--data`), as `FS_OpenRealFile`:
  bots' waypoint caches, for example, last from one start to the next.
- **Entities** (`server.rs`): allocation and reuse as `PRVM_ED_Alloc`,
  linking with the item and brush model boxes of `SV_LinkEdict`, model
  bounds from the files, precaches, and `SV_SpawnServer`'s map loading:
  the world entity, then each entity of the map through
  `SV_OnEntityPreSpawnFunction`, `spawnfunc_CLASSNAME` and
  `SV_OnEntityPostSpawnFunction`, with the default spawn flags.
- **Traces** (`world.rs`): `SV_TraceBox` through the map, the brush
  entities (turned with their angles) and the entity boxes, with
  DarkPlaces' contents masks and skips (owner, clip group,
  `existsonlyfor`). The geometry code is `rust-assets`' collision, the
  same as the viewer's.
- **Frames** (`physics.rs`): `SV_Physics`. Each frame runs, in order:
  - the console buffer;
  - `StartFrame`;
  - each entity's think and its move by `movetype`: falling, bouncing
    and flying objects; pushers (doors, platforms) carrying and pushing
    what is in their way, with `blocked`; followers and noclip;
  - the touches of triggers and of what was hit;
  - `EndFrame`.

  The players come first: the program's own movement
  (`SV_PlayerPhysics`), or the engine's when it has none or
  `sv_playerphysicsqc` is 0 (the view kick decays, then a third of the
  pitch and a roll from the side speed, and a walk with friction, a
  stronger one over ledges (`edgefriction`), `sv_accelerate`,
  `sv_airaccelerate` up to `sv_maxairspeed`, or swimming), `PlayerPreThink`, `SV_WalkMove` (slide, stairs,
  wall friction, unsticking), then `PlayerPostThink`. Bots
  (`spawnclient`) play this way, and people once they have begun. A
  predicting client's moves run as they come, each for its own length
  (`SV_Physics_ClientMove`); the frames then only run its thinks, until
  no move came for `sv_clmovement_inputtimeout` (0.2 s).

  The `sv_gameplayfix_*` cvars keep DarkPlacesRM's defaults. Not done
  yet: the sounds
  sent for a landing or a splash, and ODE physics.
- **Tags** (`tags.rs`): `gettagindex` and `gettaginfo`, with the
  models' bones (DPM, ZYM) or MD3 tags at the entity's blended frames,
  through attachments (`tag_entity`) and view models. The tag code is in
  `rust-assets` (`tags.rs`); the viewer's weapon muzzles use it too.

## The network

`net.rs` follows DarkPlacesRM's server side of `netconn.c`, `sv_main.c`,
`sv_user.c` and `host_cmd.c`, with the protocol DP7 (`sv_protocolname`'s
default). The channel (`netchan.rs`) and the message reader and writer
(`protocol.rs`) are `rust-assets`' ones, the same as the viewer's.

- **Handshake:** `getchallenge`, `connect` (protocol `darkplaces 3`,
  the challenge checked when given), `accept` or `reject`; `getinfo` and
  `getstatus` answer the server browsers.
- **Sign-on:** the server info (the client game's name, size and CRC,
  the packs to download as `curl` commands, the precaches), then
  `prespawn` (the sign-on buffer: `ambientsound`, `MSG_INIT`), `spawn`
  (`ClientConnect`, `PutClientInServer`, scores, light styles, view
  angles) and `begin`. A map change starts it again.
- **Clients' messages:** commands go to the program's
  `SV_ParseClientCommand`, which hands the engine's own back
  (`clientcommand`): `name`, `color`, `rate`, `playermodel`,
  `playerskin`, `kill`, `ping`, `pings`, `pause`. Moves fill the
  player's buttons, angles, movement and ping fields. A client silent
  for `net_messagetimeout` (300 s) is dropped.
- **Messages to clients:** `sprint`, `bprint`, `centerprint`,
  `stuffcmd`, `sound`, the `te_*` effects, particles, light styles,
  late precaches and the `Write*` built-ins, through the engine's
  buffers (`MSG_BROADCAST`, `MSG_ONE`, `MSG_ALL`, `MSG_INIT`). Each
  frame a client gets the time, its own data (`svc_clientdata`) and its
  share of the unreliable messages.
- **Server console:** `sv_cmd` runs the program's `GameCommand`, in
  order with the rest of the buffer (Rexuiz's DLC uses it).
- **Downloads** (`download`, `sv_startdownload`, `clc_ackdownloaddata`):
  a client fetches the client game whose CRC differs from its own, or a
  pack the server offers as `udp:/`, over the game connection. The
  `csqc_progname` file is always offered (uncompressed: `deflate` is
  not used); other files follow `sv_allowdownloads*` (Rexuiz allows
  files inside packs, and refuses configs, archives and the `dlcache`).
  Each packet carries a block in the room the rest leaves (entities take
  half of it at most while downloading); a gap in the acknowledgements
  sends again from the first missing byte, and the last block brings
  `cl_downloadfinished` with the size and CRC.
- **Web requests** ([`web.rs`](src/web.rs), the viewer's shared
  [`dlc`](../rust-assets/src/dlc.rs) requests): as the engine's curl,
  each on a thread, their ends taken back at the start of a frame.
  `uri_get(url, id)` makes a GET and calls `URI_Get_Callback(id,
  status, data)` (status 0, an HTTP status, or -1; the first 16383
  bytes), unless the map changed since (a new program load). With a
  content type and a separator it POSTs (`uri_post`, Rexuiz's match
  statistics to `sv_stat_url`): the separator, or a string buffer's
  strings joined by it. A signing key is left out (no d0_blind_id): the
  engine also sends unsigned when it cannot sign. `curl --pak`
  mounts a pack from a `dlcache`, or, given an `http(s)` address,
  downloads it into the user game folder's `dlcache` (the last `--data`)
  and mounts it once it is there and can be read. So a fresh install
  gets the DLC Rexuiz's code asks for: it finds a working repository
  with `uri_get` (`dlc_list.txt`) and waits for its packs before the
  first map. Rexuiz's code also uses `uri_get` for player countries,
  ban lists and ranks, as on DarkPlacesRM. Only `http` and `https`
  addresses, 120 s a request, 1 GiB a pack.
- **Saved games** (`save NAME`, `load NAME`, [`savegame.rs`](src/savegame.rs)):
  DarkPlaces' version 5 text format, written to the user's game folder:
  the first player's spawn parameters, skill, map, time and light
  styles; the globals marked for saving; each entity's fields that are
  not zero (but `*_?` names); then the extended block of light styles
  and precaches. A load starts the map, puts it all back and keeps the
  game paused until the players are back: they keep the saved spawn
  parameters and `RestoreGame` runs for each instead of `ClientConnect`.
  Rexuiz's program loads these saves and the Rust server loads its: a
  save loaded and saved again by the other is the same, line for line,
  but the boxes loading gives to entities never linked (`absmin`,
  `absmax`). An entity whose saved fields are all zero comes back free,
  and the time keeps a float's precision, as in the engine. Saved string
  buffers are left out: Rexuiz's server code makes none.
- **`saveconfig [FILE]`**: the saved cvars to `config.cfg` (or `FILE`) in
  the user's game folder, as `Cvar_WriteVariables`: every `seta` cvar,
  and the engine's saved cvars that differ from their defaults, sorted
  by name. Rexuiz's server code runs it after its own saves (quick saves
  and autosaves) to keep the slot's `_slot_descriptionN`. Nothing is
  written before a map runs, and key bindings, a client's, are left
  out.
- **Rust clients** (`clientversion rexuiz-rs...`, noted as it reaches
  the game): extras the engine does not have, each with a cvar to turn
  it off.
  - `sv_rust_packdownloads` (1): the packs this server offers at `udp:/`
    for its map (`curl --pak`) are sent, from wherever they are mounted,
    `dlcache` included, where the engine's checks refuse archives. A
    friend who lacks a map hosted from the viewer gets it this way.
  - `sv_rust_downloadblocks` (16): extra download blocks each frame, in
    packets of their own, about 800 KB/s instead of the engine's 40.
    A lost block shows as a gap in the acknowledgements; sending goes
    back to it. 0 keeps the engine's pace.
  - `sv_rust_gltf_playermodels` (1): glTF player models (`.gltf`,
    `.glb`, under `models/player/` on the server) are accepted. The
    server answers the game's `player_model_path_check` itself
    (`builtins::replace_functions`, a built-in numbered from
    `RUST_BUILTINS`): the game's rules (lower case, no spaces, no
    `_lod1`/`_lod2`/`_torso`/`_head`/`_compiled` models, under
    `models/player/`) plus those two formats. Only Rust viewers draw
    them; a DarkPlaces player sees the model missing. 0 keeps the game's
    own rule.
  - `sv_armor_glow` (1): the armour of the players a Rust viewer may
    see, sent as `rs_armor ENTITY:ARMOR...` (rounded to 5, on a change
    at most 5 times a second, and every 5 s), for the viewer to show on
    them as `sv_armor_glow_style` says. The entities are the bodies Rexuiz draws
    players with (`body`, and a split model's torso), not the players'
    own. By the same rule, `rs_mega ENTITY...` names those with more
    health than players spawn with (`g_balance_health_start`, at least
    100): megahealth. 0 sends none, 1 teammates only (team games), 2 everyone, enemies
    included. The game's own code never sends other players' armour,
    so other clients see no difference.
  - `sv_armor_glow_style` (1): how the viewers show it, sent as
    `rs_marks N`. 1: icons in the middle of the body, seen through it but
    never through walls, a red heart for megahealth and a green shield for
    armour, fainter under 100 points. 2: soft outlines that breathe, red
    for megahealth and green, yellow (100) then orange (200) for armour; up
    to two rings a player, the most important inside. With both, the
    powerups glow faster and over these, from the effects every server
    sends: the shield (`EF_RED`) purple, strength (`EF_BLUE`) blue; your own
    top outline is also on the weapon in hand. 0: none of it, the powerups'
    neither. A viewer draws nothing of this on a server that does not send
    `rs_marks`, and its player can choose another style or none
    (`viewer_player_marks`), never see more. For a style by game type, use
    the game's own hooks, `_all` running first:
    `alias sv_hook_gamestart_all "sv_armor_glow_style 1"` and
    `alias sv_hook_gamestart_ctf "sv_armor_glow_style 2"`.
  - `sv_player_flags` (1): Rust viewers show each player's country flag
    on their back, told by `rs_flags BODY:PLAYER...`, the entity drawn
    and its player's. The countries are the scoreboard's, so this needs
    `sv_ip2country 1` and the flag package (`flagicons`); bots without a
    country (`sv_ip2country_bot_flag`) have a robot flag. 0, or a
    server that does not send it: no flags. Each player can hide them
    (`viewer_player_flags 0`).
- **Public server list:** with `sv_public 1` (0 by default) the server
  sends `heartbeat DarkPlaces` from its game port to the masters
  (`NetConn_Heartbeat`): `sv_masterextra1` (`dpmaster.deathmask.net`),
  `sv_masterextra2` (`dpmaster.tchr.no`) and the admin's `sv_master1`
  to `sv_master4` (empty), each `HOST` or `HOST:PORT` (27950 by
  default); emptying one stops the heartbeats to it. It goes at once
  when a map starts, within 30 s when the players change, else every
  `sv_heartbeatperiod` seconds (120, kept between 30 and 270). The
  masters then ask `getinfo`; the answer names the game `Nexuiz`, as
  DarkPlacesRM's does, so that Rexuiz's clients (`getservers Nexuiz 3`)
  find it.
- **Players' systems:** a Rust viewer ends its `clientversion` with its
  system (`rexuiz-rs-b885-linux`); with `sv_client_os 1` (the default)
  the server sends each Rust viewer the list (`rs_os ENTITY:SYSTEM...`,
  and the build numbers in `rs_build ENTITY:BUILD...`,
  on a change at most 5 times a second, and every 5 s) for an `os`
  column on its scoreboard. 0 sends none.
- **Maps for the Rust client:** a map whose worldspawn sets
  `"rust_client_only" "1"` (tools/maps/bocachica) uses what only the Rust
  client draws. A client that has not said it is one
  (`clientversion rexuiz-rs...`) `RUST_CLIENT_GRACE` (4 s) after `begin`
  is told where to get it (`svc_print` and `svc_centerprint`), then
  dropped `RUST_CLIENT_READ_TIME` (8 s) later. Bots are never checked; a
  map without the key changes nothing. To let everyone in, remove the key
  from the map.
- **Map changes:** `changelevel NAME` (what Rexuiz's map rotation and
  votes queue with `localcmd`) keeps everyone: `SetChangeParms` saves
  each player's parameters and `serverflags`. `map NAME` drops everyone
  first; `restart` loads the same map. A map that is not there changes
  nothing. Like `SV_SpawnServer`, a later map runs `SV_Shutdown`,
  reloads `progs.dat` (globals, strings and `addstat`s start over),
  settles for `sv_init_frame_count` (2) frames of 0.1 s, then sends
  people the server info again and brings bots back at once
  (`ClientConnect`, `PutClientInServer`).

### Entity updates

`entframes.rs` follows `SV_PrepareEntitiesForSending`,
`SV_WriteEntitiesToClient` and `protocol.c`'s `EntityFrame5_*` and
`EntityFrameCSQC_*`. The update format (`E5_*` bits, the state, reading
and writing) is `rust-assets`' `entframe.rs`, which the viewer reads
with.

- **Preparing:** once a frame, each entity with a model, a light or an
  effect becomes a network state: model, frame, skin, effects, alpha,
  scale, colours, light, glow, attachment, trail, frame groups
  (`sendcomplexanimation`). Its culling box (the model's bounds for its
  rotation, widened by its lights) and the PVS clusters the box touches
  are kept until it moves. A CSQC entity hands its `SendFlags` (or all
  of them on a new `Version`) to every client.
- **Culling, per client:** its own entity always; the others pass
  `customizeentityforclient`, `nodrawtoclient`, `drawonlytoclient`
  (`existsonlyfor`), `viewmodelforclient`, their parent for attached
  ones, then the PVS around the eyes (`sv_cullentities_pvs`, 1) and
  lines of sight through the map's node tree (`sv_cullentities_trace`,
  which Rexuiz sets; a seen entity stays for `_delay` seconds). The eyes
  are the view, the eye `_prediction_time` ahead and the places
  `camera_transform` entities (warpzones, cameras) show. Brush models
  are never traced; doors do not hide entities
  (`sv_cullentities_trace_entityocclusion` is not supported).
- **CSQC entities** go first in `svc_csqcentities`, each written by its
  `SendEntity` function into the packet (`MSG_ENTITY`) with the flags
  the client still needs; a refusal removes it.
- **DP7 frames:** what the client is assumed to have is kept per
  entity; the changes go most urgent first (the viewer, then by waiting
  time, players, removals, big changes, nearness), as many as fit in
  1400 bytes, after the stats that changed (`addstat` ones included).
  Each frame is logged; when `clc_ackframe` skips frames, their updates
  and stats are marked again, and CSQC flags recovered the same way.

Differences from the engine: the packet logs are sorted by number where
the engine's `qsort` call is mistaken; skeletons (`skeletonindex`) are
not sent; frame-group ages are not shortened for looping animations.

`WritePicture` (the map vote's previews, asked with `cmd mv_getpic`)
sends the picture as the engine's `Image_Compress` does
(`rexuiz_assets::image::compress`): halved until it has at most 32², 64²,
128² or 256² pixels for the size allowed, then a JPEG whose quality
starts at the engine's guess plus `sv_writepicture_quality` (10) and
drops until it fits. A picture missing or too big is sent with a size
of 0, as the engine does. Unlike the engine, the JPEGs are not cached.

`rexuiz-server` runs a dedicated server:

```sh
cargo run --release -p rexuiz-server -- --port 26000 --map accident +bot_number 2
```

`--data DIR` mounts a game directory (the Rexuiz install's by
default), `--maxplayers N` sets the slots (8), and `+COMMAND ARGS` runs
console commands before the map starts. The standard input is the
console; `quit` stops.

Code both the viewer and the server need lives once in `rust-assets`:
collision, Quake math (`math.rs`), text helpers (`text.rs`: colour codes,
info strings, CRC-16, patterns), file searches, the network channel,
the protocol's messages, the entity updates and the map's visibility
(`bsp.rs`: fat PVS, box clusters, line of sight).

## Performance

`prvm_profile [N]` (console) turns the program's time profile on, then
prints its `N` (30) costliest functions by their own time, with their
calls and time including what they called, and the built-ins' time
([`Profile`](src/vm.rs)). `busy_games_frame_time` (an ignored test)
runs 16 bots on `aggressor` and prints frame times and that profile:
in a release build on an Intel Core i5-10600K, a frame takes 2.3 ms on average,
the 99th percentile 11 ms, the worst 17 ms (a tick is 16.7 ms).

- Traces are most of the cost: the bots' sight and route planning
  (`traceline`, `tracebox`, 330,000 calls a minute). A trace skips the
  map's brushes whose bounds the move's segment, widened by its box,
  cannot touch, rather than all those in the box swept from start to
  end: a long diagonal sight line went from 8 µs to 2.4 µs. The skip
  is conservative; a unit test finds the same hits as clipping every
  brush.
- `fopen` for reading checks that the file is there and reads it at the
  first `fgets`: `file_exists` (an open and a close) no longer
  unpacks a model, which took 17 ms during a respawn.
- The longest frames left are Rexuiz's own bots planning their routes
  (`navigation_routerating`), as on DarkPlacesRM.

## Tests

`cargo test -p rexuiz-server` runs hand-assembled programs:
- recursion keeping each call's locals;
- built-ins with their arguments and strings;
- entity fields through addresses;
- errors, then a run again;
- `OP_STATE`;
- engine strings.

`cargo test -p rexuiz-server -- --ignored` also loads Rexuiz's
`progs.dat` from `~/Rexuiz/data`. It checks the functions the engine
calls, then runs every function that calls no other one. It then spawns
the map `accident`: 272 entities in 0.3 s in a release build. The game
prints what Rexuiz's own dedicated server prints for that map (the
fallback to Capture The Flag, the player model). It then runs 10 s of frames: after
them, the doors, platforms and flags are where Rexuiz's own dedicated
server has them (`prvm_edicts server`), with 705 entities in use against
704. Once the waypoints are linked, a frame takes about 60 µs. With
`bot_number 4`, four bots join, spawn and run 1 to 3.5 km in 20 s of
play, staying on the map. A client then joins through the server's
packet handling and the shared channel: challenge, accept, server info,
`prespawn`, `spawn`, `begin`, and moves whose view angles reach its
entity; entity frames go out, CSQC and network entities, and are
acknowledged. With `bot_number 2`, `changelevel aggressor` brings both
bots to the new map, a missing map is refused and `map accident` starts
over. The joined client then downloads the client game (cut to 60 KB),
with one block lost on purpose and sent again, and gets the right
bytes and CRC; nasty names, configs and missing files are refused.
Unit tests write DP7 frames and read them back with the
viewer's reader: changes, removals, priorities, a full packet, lost
frames sent again.
