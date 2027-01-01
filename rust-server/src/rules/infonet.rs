//! Map info entities and address parsing: `server/info.qc` (the
//! `info_null`, spawn point, location, teleport destination and
//! intermission entities) and the address parts of `server/net.qc`
//! (`net_ip_parse` and its IPv4 and IPv6 forms).
//! Switched by `sv_rust_info_net`.
//!
//! Compatibility kept from the QuakeC as compiled:
//! - the intermission's pitch is negated as `0 - x` (no `-0`);
//! - an IPv6 address without `::` needs 7 colons; with one, `:0` is
//!   added for each missing group, the text after the `::`'s first
//!   colon appended (so `a::b` gives `a:0:...:0:b`), then a leading or
//!   trailing `:` padded with `0`;
//! - the IPv6 prefixes are the texts before the 2nd, 3rd and 4th colons.

use super::{arg, ent, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};

/// A void function's result: the return slot left as it is.
fn void(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

/// A float result of a call.
fn f(v: [u32; 3]) -> f32 {
    f32::from_bits(v[0])
}

/// Whether the strings `a` and `b` have the same text (`==` on strings).
fn same(env: &RuleEnv, a: u32, b: u32) -> bool {
    env.vm.string(a as i32) == env.vm.string(b as i32)
}

/// `void() spawnfunc_info_null`: the entity removed at once.
pub(super) const SPAWNFUNC_INFO_NULL: Rule = Rule {
    function: "spawnfunc_info_null",
    cvar: "sv_rust_info_net",
    code: 0xa593073047e671e2,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["self"],
    calls: &["remove"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.call(0, &[ent(me)])?;
        void(env)
    }),
};

/// `void() spawnfunc_info_player_deathmatch`: a spawn point, moved out
/// of solids as set (`spawn_relocate`), with a generated waypoint at its
/// fixed origin for the bots.
pub(super) const SPAWNFUNC_INFO_PLAYER_DEATHMATCH: Rule = Rule {
    function: "spawnfunc_info_player_deathmatch",
    cvar: "sv_rust_info_net",
    code: 0x60d649872e5ad6ca,
    parms: &[],
    returns: 0,
    fields: &["classname", "origin"],
    globals: &["self", "WAYPOINTFLAG_GENERATED"],
    calls: &["spawn_relocate", "waypoint_fixorigin", "waypoint_spawn"],
    strings: &["info_player_deathmatch"],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field(me, 0, env.string(0)[0])?;
        env.call(0, &[])?;
        let me = env.global(0);
        let origin = env.field_vector(me, 1)?;
        let org = env.call(1, &[origin])?;
        let flag = [env.global(1), 0, 0];
        env.call(2, &[org, org, flag])?;
        void(env)
    }),
};

/// `void() spawnfunc_info_player_teamN`: a team's spawn point (`.team`
/// the team's color), then like `info_player_deathmatch`.
macro_rules! team_spawnfunc {
    ($name:ident, $function:literal, $code:literal, $color:literal) => {
        #[doc = concat!("`void() ", $function, "`: a spawn point of team `", $color, "`.")]
        pub(super) const $name: Rule = Rule {
            function: $function,
            cvar: "sv_rust_info_net",
            code: $code,
            parms: &[],
            returns: 0,
            fields: &["team"],
            globals: &["self", $color],
            calls: &["spawnfunc_info_player_deathmatch"],
            strings: &[],
            run: RuleRun::Acts(|env, _| {
                let me = env.global(0);
                let color = env.global(1);
                env.set_field(me, 0, color)?;
                env.call(0, &[])?;
                void(env)
            }),
        };
    };
}

team_spawnfunc!(SPAWNFUNC_INFO_PLAYER_TEAM1, "spawnfunc_info_player_team1", 0xfa5c29913ea184de, "COLOR_TEAM1");
team_spawnfunc!(SPAWNFUNC_INFO_PLAYER_TEAM2, "spawnfunc_info_player_team2", 0x3997d6709615f513, "COLOR_TEAM2");
team_spawnfunc!(SPAWNFUNC_INFO_PLAYER_TEAM3, "spawnfunc_info_player_team3", 0xb999c31a14e1afa3, "COLOR_TEAM3");
team_spawnfunc!(SPAWNFUNC_INFO_PLAYER_TEAM4, "spawnfunc_info_player_team4", 0x660576d01a4a06d3, "COLOR_TEAM4");

/// `void() spawnfunc_info_location`: a `target_location` named by its
/// `netname` (its `message`).
pub(super) const SPAWNFUNC_INFO_LOCATION: Rule = Rule {
    function: "spawnfunc_info_location",
    cvar: "sv_rust_info_net",
    code: 0x4d30ff1a880896b7,
    parms: &[],
    returns: 0,
    fields: &["classname", "message", "netname"],
    globals: &["self"],
    calls: &[],
    strings: &["target_location"],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field(me, 0, env.string(0)[0])?;
        let name = env.field(me, 2)?;
        env.set_field(me, 1, name)?;
        void(env)
    }),
};

/// `void() spawnfunc_info_teleport_destination`: a destination nothing
/// targets (no `targetname`, or `nottargeted` set) aborted with an error
/// (`objerror`).
pub(super) const SPAWNFUNC_INFO_TELEPORT_DESTINATION: Rule = Rule {
    function: "spawnfunc_info_teleport_destination",
    cvar: "sv_rust_info_net",
    code: 0x4fa91942ccc5d7f7,
    parms: &[],
    returns: 0,
    fields: &["nottargeted", "targetname"],
    globals: &["self"],
    calls: &["vm_objerror"],
    strings: &["", "^3Teleport destination without a targetname"],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let targeted = env.field_float(me, 0)? == 0.0 && !same(env, env.field(me, 1)?, env.string(0)[0]);
        if !targeted {
            env.call(0, &[env.string(1)])?;
        }
        void(env)
    }),
};

/// `void() info_intermission_setup_angles`: the intermission camera
/// turned toward the first entity its `target` names (pitch negated,
/// no roll); left as it is when there is none.
pub(super) const INFO_INTERMISSION_SETUP_ANGLES: Rule = Rule {
    function: "info_intermission_setup_angles",
    cvar: "sv_rust_info_net",
    code: 0x2979b6b5e752b264,
    parms: &[],
    returns: 0,
    fields: &["target", "targetname", "angles", "origin"],
    globals: &["self"],
    calls: &["find", "vectoangles"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let target = env.field(me, 0)?;
        let e = env.call(0, &[ent(0), [env.field_ofs(1), 0, 0], [target, 0, 0]])?[0];
        if !Vm::truth(e) {
            return void(env);
        }
        let me = env.global(0);
        let to = env.field_vec(e, 3)?;
        let from = env.field_vec(me, 3)?;
        let dir = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
        let angles = env.call(1, &[vec3(dir)])?;
        let mut a = [f32::from_bits(angles[0]), f32::from_bits(angles[1]), f32::from_bits(angles[2])];
        a[0] = 0.0 - a[0];
        a[2] = 0.0;
        env.set_field_vec(me, 2, a)?;
        void(env)
    }),
};

/// `void() spawnfunc_info_intermission`: an intermission camera, its
/// `mangle` as angles when it has none, no roll, aimed at its `target`
/// once the map's entities exist (`INITPRIO_FIRST`).
pub(super) const SPAWNFUNC_INFO_INTERMISSION: Rule = Rule {
    function: "spawnfunc_info_intermission",
    cvar: "sv_rust_info_net",
    code: 0x1a6ad15242fdf30c,
    parms: &[],
    returns: 0,
    fields: &["angles", "mangle", "target"],
    globals: &["self"],
    calls: &["entity_initialize", "info_intermission_setup_angles"],
    strings: &[""],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let angles = env.field_vec(me, 0)?;
        let mangle = env.field_vec(me, 1)?;
        let mut a = angles;
        if angles == [0.0; 3] && mangle != [0.0; 3] {
            a = mangle;
        }
        a[2] = 0.0;
        env.set_field_vec(me, 0, a)?;
        if !same(env, env.field(me, 2)?, env.string(0)[0]) {
            let setup = [env.function(1), 0, 0];
            env.call(0, &[ent(me), setup, arg(0.0)])?;
        }
        void(env)
    }),
};

/// The prefixes' globals in the rules below: `net_ip_pref1` to `4`.
const NET_IP_PREFS: [&str; 4] = ["net_ip_pref1", "net_ip_pref2", "net_ip_pref3", "net_ip_pref4"];

/// `float(string s) net_ip_parse_v4`: whether `s` has 3 dots (the
/// first not leading); then its first 1, 2, 3 numbers and the whole
/// address in `net_ip_pref1` to `4`.
pub(super) const NET_IP_PARSE_V4: Rule = Rule {
    function: "net_ip_parse_v4",
    cvar: "sv_rust_info_net",
    code: 0x8b0a00c99f2fd7c8,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &NET_IP_PREFS,
    calls: &["vm_strstrofs", "vm_substring"],
    strings: &["."],
    run: RuleRun::Acts(|env, a| {
        let s = a[0];
        let dot1 = f(env.call(0, &[s, env.string(0), arg(0.0)])?);
        if dot1 <= 0.0 {
            return Ok(super::float(0.0));
        }
        let dot2 = f(env.call(0, &[s, env.string(0), arg(dot1 + 1.0)])?);
        if dot2 < 0.0 {
            return Ok(super::float(0.0));
        }
        let dot3 = f(env.call(0, &[s, env.string(0), arg(dot2 + 1.0)])?);
        if dot3 < 0.0 {
            return Ok(super::float(0.0));
        }
        for (k, dot) in [dot1, dot2, dot3].into_iter().enumerate() {
            let p = env.call(1, &[s, arg(0.0), arg(dot)])?;
            env.set_global(k, p[0]);
        }
        env.set_global(3, s[0]);
        Ok(super::float(1.0))
    }),
};

/// `float(string s) net_ip_parse_v6`: whether `s` is an IPv6 address
/// (2 to 7 colons, 7 without `::`); then its full form in
/// `net_ip_pref4` and its first 2, 3, 4 groups in `net_ip_pref1` to `3`
/// (see the module for the expansion).
pub(super) const NET_IP_PARSE_V6: Rule = Rule {
    function: "net_ip_parse_v6",
    cvar: "sv_rust_info_net",
    code: 0x79c9692f78ec2508,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &NET_IP_PREFS,
    calls: &["vm_strstrofs", "vm_substring", "vm_strcat"],
    strings: &[":", "::", ":0", "0"],
    run: RuleRun::Acts(|env, a| {
        const C_STRSTROFS: usize = 0;
        const C_SUBSTRING: usize = 1;
        const C_STRCAT: usize = 2;
        let s = a[0];
        let colon = env.string(0);
        let mut count = 0.0f32;
        let mut pos = -1.0f32;
        loop {
            pos = f(env.call(C_STRSTROFS, &[s, colon, arg(pos + 1.0)])?);
            if !(pos >= 0.0) {
                break;
            }
            count += 1.0;
        }
        if count <= 1.0 || count > 7.0 {
            return Ok(super::float(0.0));
        }
        let double = f(env.call(C_STRSTROFS, &[s, env.string(1), arg(0.0)])?);
        if double < 0.0 && count < 7.0 {
            return Ok(super::float(0.0));
        }
        let mut s1 = env.call(C_SUBSTRING, &[s, arg(0.0), arg(double)])?;
        let s2 = env.call(C_SUBSTRING, &[s, arg(double + 1.0), arg(-1.0)])?;
        let mut i = count - 1.0;
        while i < 7.0 {
            s1 = env.call(C_STRCAT, &[s1, env.string(2)])?;
            i += 1.0;
        }
        s1 = env.call(C_STRCAT, &[s1, s2])?;
        let head = env.call(C_SUBSTRING, &[s1, arg(0.0), arg(1.0)])?;
        if same(env, head[0], colon[0]) {
            s1 = env.call(C_STRCAT, &[env.string(3), s1])?;
        }
        let tail = env.call(C_SUBSTRING, &[s1, arg(-1.0), arg(1.0)])?;
        if same(env, tail[0], colon[0]) {
            s1 = env.call(C_STRCAT, &[s1, env.string(3)])?;
        }
        env.set_global(3, s1[0]);
        let mut pos = -1.0f32;
        let mut count = 0.0f32;
        loop {
            pos = f(env.call(C_STRSTROFS, &[s1, colon, arg(pos + 1.0)])?);
            if !(pos >= 0.0) {
                break;
            }
            count += 1.0;
            let k = if count == 2.0 {
                0
            } else if count == 3.0 {
                1
            } else if count == 4.0 {
                2
            } else {
                continue;
            };
            let p = env.call(C_SUBSTRING, &[s1, arg(0.0), arg(pos)])?;
            env.set_global(k, p[0]);
            if k == 2 {
                break;
            }
        }
        Ok(super::float(1.0))
    }),
};

/// `float(string s) net_ip_parse`: `s` parsed as an IPv4 address when
/// it has a dot, else as an IPv6 one when it has a colon, else false.
pub(super) const NET_IP_PARSE: Rule = Rule {
    function: "net_ip_parse",
    cvar: "sv_rust_info_net",
    code: 0x9918073ce9c41594,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["vm_strstrofs", "net_ip_parse_v4", "net_ip_parse_v6"],
    strings: &[".", ":"],
    run: RuleRun::Acts(|env, a| {
        for k in 0..2 {
            if f(env.call(0, &[a[0], env.string(k), arg(0.0)])?) >= 0.0 {
                let r = env.call(1 + k, &[a[0]])?;
                return Ok(Some(r));
            }
        }
        Ok(super::float(0.0))
    }),
};

