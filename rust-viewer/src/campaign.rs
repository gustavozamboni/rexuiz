//! Rexuiz's campaigns (`menu-server/campaign.qc`, the Singleplayer
//! dialog's Campaign tab): their levels, the progress the game's server
//! saves in `campaign.cfg`, and the cvars that start a level on the
//! dedicated server ([`crate::server`]). The server's own campaign code
//! then plays it: bots, skill, limits and settings from the level, the
//! next level after a win, and the progress written back.

/// One level (`campaign_entry`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Level {
    /// `_gametype` name (`single`, `coop`, `dm`...).
    pub game_type: &'static str,
    pub map: &'static str,
    /// Bots the server adds; `maxplayers` is one more.
    pub bots: u32,
    /// The bots' base skill, scaled by the difficulty on the server.
    pub skill: u32,
    /// The frag limit the server sets (0: none).
    pub limit: u32,
    /// Cvars set for the level only (`NAME VALUE; NAME VALUE`).
    pub settings: &'static str,
    /// The short title ("DM: Running Man (1on1)").
    pub title: &'static str,
    /// The long description, lines apart by `\n`.
    pub text: &'static str,
}

/// One campaign: `name` is `g_campaign_name`'s value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Campaign {
    pub name: &'static str,
    /// The tab's button.
    pub button: &'static str,
    /// `campaign_title` (empty for `spdemo`).
    pub title: &'static str,
    pub levels: &'static [Level],
}

/// The campaigns, in the order of the tab's buttons.
pub const CAMPAIGNS: [Campaign; 4] = [
    Campaign {
        name: "rexclassic",
        button: "Classic Campaign",
        title: "Rexuiz Classic Campaign",
        levels: &[
            Level { game_type: "single", map: "e1m1", bots: 0, skill: 1, limit: 0, settings: "", title: "Episode 1", text: "First episode from the original Quake(r) from id Software" },
            Level { game_type: "single", map: "e2m1", bots: 0, skill: 1, limit: 0, settings: "", title: "Episode 2", text: "Second episode from the original Quake(r) from id Software" },
            Level { game_type: "single", map: "e3m1", bots: 0, skill: 1, limit: 0, settings: "", title: "Episode 3", text: "Third episode from the original Quake(r) from id Software" },
            Level { game_type: "single", map: "e4m1", bots: 0, skill: 1, limit: 0, settings: "", title: "Episode 4", text: "Fourth episode from the original Quake(r) from id Software" },
            Level { game_type: "single", map: "e5m1", bots: 0, skill: 1, limit: 0, settings: "", title: "Final", text: "Final level from the original Quake(r) from id Software" },
        ],
    },
    Campaign {
        name: "rexsurvival",
        button: "Survival Campaign",
        title: "Rexuiz Survival Campaign",
        levels: &[
            Level { game_type: "surv", map: "dangerous_swamp", bots: 0, skill: 1, limit: 0, settings: "", title: "Swamp", text: "" },
            Level { game_type: "surv", map: "spider_lair", bots: 0, skill: 1, limit: 0, settings: "", title: "Spider lair", text: "" },
            Level { game_type: "surv", map: "ufo_invasion", bots: 0, skill: 1, limit: 0, settings: "", title: "UFO", text: "" },
            Level { game_type: "surv", map: "survive_pyramid", bots: 0, skill: 1, limit: 0, settings: "", title: "Pyramid", text: "" },
            Level { game_type: "surv", map: "dark_church", bots: 0, skill: 1, limit: 0, settings: "", title: "Church", text: "" },
            Level { game_type: "surv", map: "survive_arena", bots: 0, skill: 1, limit: 0, settings: "", title: "Arena", text: "" },
            Level { game_type: "surv", map: "rex2dsurvdemo", bots: 0, skill: 1, limit: 0, settings: "", title: "2d special", text: "" },
            Level { game_type: "surv", map: "surv_snowplace", bots: 0, skill: 1, limit: 0, settings: "", title: "Snow place", text: "" },
            Level { game_type: "surv", map: "surv_canyon", bots: 0, skill: 1, limit: 0, settings: "", title: "Canyon", text: "" },
            Level { game_type: "surv", map: "rextopviewsurvdemo", bots: 0, skill: 1, limit: 0, settings: "", title: "Top-view special", text: "" },
            Level { game_type: "surv", map: "survive_desert", bots: 0, skill: 1, limit: 0, settings: "", title: "Desert", text: "" },
            Level { game_type: "surv", map: "area51", bots: 0, skill: 1, limit: 0, settings: "", title: "Secret base", text: "" },
            Level { game_type: "surv", map: "failed_experiment", bots: 0, skill: 1, limit: 0, settings: "", title: "Failed experiment", text: "Final challenge" },
        ],
    },
    Campaign {
        name: "rexuiz",
        button: "Arena Training",
        title: "Rexuiz Multiplayer Training Campaign",
        levels: &[
            Level { game_type: "coop", map: "rextutor", bots: 0, skill: 1, limit: 0, settings: "", title: "Basic tutorial", text: "Welcome to Rexuiz!\n\nYou'll start off with this simple guided tutorial, which will teach you some very basic things about Rexuiz which might not seem obvious at first.\n" },
            Level { game_type: "dm", map: "runningman_1on1remix", bots: 1, skill: 1, limit: 10, settings: "", title: "DM: Running Man (1on1)", text: "Welcome to the Rexuiz Campaign!\n\nFirst of all, you're going to learn the controls of the game by playing an easy 1on1 deathmatch against a single unskilled bot.\n\nFirst one to kill the other 10 times wins." },
            Level { game_type: "dm", map: "darkzone", bots: 2, skill: 2, limit: 15, settings: "", title: "DM: Q1DM6 Remake", text: "On this remake of a beloved level from the original Quake(r) from id Software, you'll face two bots on a somewhat higher skill level.\n\n15 frags will make you a winner here." },
            Level { game_type: "dm", map: "desertfactory", bots: 3, skill: 3, limit: 20, settings: "", title: "DM: Desert Factory", text: "You're fighting three enemies in a deserted factory. Watch out for the hot pipes, as they can kill you.\n\nThe game ends once someone, hopefully you, will have 20 frags." },
            Level { game_type: "dm", map: "soylent", bots: 1, skill: 4, limit: 20, settings: "", title: "DM: Soylent Space", text: "This time, you will face a single bot on an interesting space arena that allows many movement tricks. Try to learn these tricks so you can find your enemy faster.\n\nYou win once you have 20 frags." },
            Level { game_type: "dm", map: "skyway", bots: 3, skill: 5, limit: 15, settings: "g_profile minsta", title: "SPECIAL: Skyway", text: "MinstaGib means that everyone is equipped with a single weapon that both kills with one shot, and can be used for jumping like the Laser can.\n\nLearn using it to fight off the three enemies that somehow have arrived here too!\n\nThe frag limit is 15." },
            Level { game_type: "dm", map: "starship", bots: 4, skill: 6, limit: 15, settings: "g_akimbo_weapons all", title: "SPECIAL: Starship", text: "Fight four bots in a starship especially built for fighting inside." },
            Level { game_type: "tdm", map: "toxic", bots: 3, skill: 6, limit: 20, settings: "", title: "TDM: Toxic", text: "In Team Deathmatch, there are two teams fighting each other. The frags of each team are added up, and the first team reaching 20 frags wins.\n\nMake your team this winning team!" },
            Level { game_type: "tdm", map: "aggressor", bots: 3, skill: 7, limit: 20, settings: "", title: "TDM: Aggressor", text: "Now that you are getting the hang of team deathmatch, let's increase the skill of the bots.\n\nTry to keep them from fragging you!" },
            Level { game_type: "tdm", map: "downer", bots: 5, skill: 7, limit: 30, settings: "", title: "TDM: Downer", text: "A relatively small map, and more bots, may make this interesting.\n\nWill the adrenaline make you stronger or weaker?" },
            Level { game_type: "tdm", map: "warfare", bots: 3, skill: 7, limit: 30, settings: "", title: "TDM: Warfare", text: "Greetings to Orbb, who was on this map before you!\n\nFor some contrast, you're now facing only few bots on a larger map. You should know what to do now.\n\nOf course, always avoid hitting team mates, as that damage reflects back to you." },
            Level { game_type: "dm", map: "strength", bots: 4, skill: 8, limit: 20, settings: "g_start_weapon_fireball 1; g_start_weapon_laser 0; g_start_weapon_shotgun 0; g_use_ammunition 0; g_pickup_weapons 0", title: "SPECIAL: Strength", text: "Time to Burn" },
            Level { game_type: "kh", map: "stormkeep2", bots: 5, skill: 8, limit: 500, settings: "g_kh_teams 2", title: "KH: Stormkeep 2", text: "In Key Hunt, your goal is to collect the keys from the other teams. You must bring all keys together to get 100 points, and the game will end at 500." },
            Level { game_type: "kh", map: "aneurysm", bots: 5, skill: 8, limit: 600, settings: "g_kh_teams 3", title: "KH: Aneurysm", text: "On this industrial arena, you are fighting two other teams. As before, you must bring all keys together, for 200 points this time. The total you have to reach is 600." },
            Level { game_type: "kh", map: "bleach", bots: 8, skill: 8, limit: 1000, settings: "g_kh_teams 3", title: "KH: Bleach", text: "Three Teams Eight Bots.\n\nDo your best.\n\nOver." },
            Level { game_type: "kh", map: "dieselpower", bots: 3, skill: 8, limit: 500, settings: "g_kh_teams 2", title: "KH: Diesel Power", text: "A large map, and just two bots per team, 4 total. You'll be running around the map all the time, so learn doing it fast.\n\nBy the way, Key Hunt can be played online on quite some servers. You should be ready for online KH play after this match." },
            Level { game_type: "dm", map: "silvercity", bots: 5, skill: 8, limit: 30, settings: "g_profile minsta", title: "SPECIAL: SilverCity", text: "You now know MinstaGib..." },
            Level { game_type: "ctf", map: "basementctf", bots: 1, skill: 9, limit: 100, settings: "", title: "CTF: Basement", text: "Welcome to the Capture The Flag game mode. Here, you are supposed to take the enemy flag, and bring it back to yours.\n\nAlso, you have to prevent the enemy from doing the same, as you can only capture his flag when your flag is still at your base.\n\nLet's start out easy, with a single bot in the enemy team. 100 points win." },
            Level { game_type: "ctf", map: "runningmanctf", bots: 3, skill: 9, limit: 100, settings: "", title: "CTF: Running Man", text: "Now that you have played a simple CTF match, let's try one with team mates.\n\nDo not shoot your team mate, and let him protect you while you carry the flag back home." },
            Level { game_type: "ctf", map: "bloodprisonctf", bots: 5, skill: 9, limit: 150, settings: "", title: "CTF: Blood Prison", text: "Let's try the same with a total of 6 players." },
            Level { game_type: "ctf", map: "accident", bots: 5, skill: 9, limit: 100, settings: "", title: "CTF: Accident", text: "Enough of the CTF training arenas - you can now play on the real thing, namely, this industrial CTF level which you can find on many online servers too. Just remember that this map is called 'accident'." },
            Level { game_type: "dm", map: "evilspace", bots: 3, skill: 10, limit: 9, settings: "g_start_weapon_shotgun 0; g_pickup_items 0", title: "SPECIAL: [evilspace]", text: "All you get is a Laser.\n\nWell, I think you know how to use it to push the bots off this map into the deadly void..." },
            Level { game_type: "dom", map: "basement", bots: 1, skill: 10, limit: 70, settings: "", title: "DOM: Basement", text: "Domination: take control points so they show the color of your team, and make the enemies not take yours. Points are awarded for holding a control point.\n\n70 points win." },
            Level { game_type: "dom", map: "runningman", bots: 3, skill: 10, limit: 100, settings: "", title: "DOM: Running Man", text: "This time it's a bigger map and you get a team mate to help you capture the control points.\n\n3 bots, and 100 points to win." },
            Level { game_type: "dom", map: "slimepit", bots: 5, skill: 11, limit: 100, settings: "", title: "DOM: The Slime Pit", text: "An old, rusty industrial arena on which you have to watch out for slime...\n\nNote: while trying to capture one control point after another, you should keep an eye on your already captured control points, and defend them from incoming enemies." },
            Level { game_type: "dom", map: "ruiner", bots: 5, skill: 12, limit: 100, settings: "", title: "DOM: RUINER", text: "You got through The Slime Pit, go wash off that goo and try one last round of Domination here.\n\nYou may want to enable reflections in the Effects menu, but don't get carried away by them, as there still are control points to worry about..." },
            Level { game_type: "ctf", map: "eggandbacon", bots: 7, skill: 13, limit: 200, settings: "", title: "SPECIAL: Egg & Bacon", text: "An arena especially for spamming around with all the weapons. Enjoy it, and when you had enough of it, bring the enemy flag home...\n\nYou will notice some odd weapons here that haven't appeared before, by the way. Learn using them." },
            Level { game_type: "race", map: "racetrack", bots: 0, skill: 0, limit: 3600, settings: "", title: "Race: Racetrack", text: "Race is about running as fast as possible on the map, by jumping at the right times, and using your weapons to gain more speed.\n\nOn this map, you have to finish a lap in 36.0 seconds to proceed. The mortar which you will find behind you may be an useful tool for this." },
            Level { game_type: "dm", map: "final_rage", bots: 3, skill: 14, limit: 20, settings: "g_start_weapon_rocketlauncher 1; g_start_weapon_laser 0; g_start_weapon_shotgun 0; g_use_ammunition 0; g_pickup_weapons 0", title: "SPECIAL: Final rage", text: "Missiles... try playing with them, to let them blow up directly in the face of your enemies.\n\nThe final is near..." },
            Level { game_type: "dm", map: "reslimed", bots: 2, skill: 15, limit: 15, settings: "", title: "DM: Slimepit Revisited", text: "It is crucial to actually dodge rockets here. Also, there are traps on this map that you can activate to hurt your opponents - find then!" },
            Level { game_type: "dm", map: "bluesky", bots: 3, skill: 16, limit: 15, settings: "", title: "DM: Blue Sky", text: "And the sky is the limit... enjoy the view and try to keep alive! Your 3 enemies will try to hit you using the Nex and other weapons suitable for long distances, so never stop moving!" },
            Level { game_type: "dm", map: "farewell", bots: 4, skill: 17, limit: 15, settings: "", title: "DM: Farewell", text: "Show your enemies no mercy in this medieval arena, as they certainly will have none on you!\n\nThis is the last level before the final." },
            Level { game_type: "dm", map: "bloodprison", bots: 5, skill: 18, limit: 15, settings: "", title: "DM: Blood Prison", text: "THE FINAL\n\nUse all you have learned so far and win the campaign if you can!" },
        ],
    },
    Campaign {
        name: "spdemo",
        button: "Single Player (Demo)",
        title: "",
        levels: &[
            Level { game_type: "single", map: "rexsp01_city", bots: 0, skill: 1, limit: 0, settings: "", title: "City", text: "Escape from the invaded city" },
            Level { game_type: "single", map: "rexsp02_lavacastle", bots: 0, skill: 1, limit: 0, settings: "", title: "Lava castle", text: "Find the aircraft in the lava castle" },
            Level { game_type: "single", map: "rexsp03_snowbase", bots: 0, skill: 1, limit: 0, settings: "", title: "Snow base", text: "Leave planet trough the space portal" },
            Level { game_type: "single", map: "rexsp04_deepspace", bots: 0, skill: 1, limit: 0, settings: "", title: "Deep space station", text: "Continue your journey trough the transfer station in deep space" },
            Level { game_type: "single", map: "rexsp05_brokenplace", bots: 0, skill: 1, limit: 0, settings: "", title: "Broken place", text: "Teleportation failed... Find the exit" },
            Level { game_type: "single", map: "rexsp06_ruines", bots: 0, skill: 1, limit: 0, settings: "", title: "Ruines", text: "Destroy the enemy boss who hidding in ruines" },
            Level { game_type: "single", map: "rexsp07_waterworld", bots: 0, skill: 1, limit: 0, settings: "", title: "Water world", text: "Find exit from this abandoned and flooded complex" },
            Level { game_type: "single", map: "rexsp08_wastefactory", bots: 0, skill: 1, limit: 0, settings: "", title: "Waste factory", text: "Defeat the boss of waste factory" },
        ],
    },
];

/// The campaign named `name` (`g_campaign_name`); the first when unknown,
/// as the tab's first button is pressed when it opens.
pub fn find(name: &str) -> &'static Campaign {
    CAMPAIGNS.iter().find(|c| c.name == name).unwrap_or(&CAMPAIGNS[0])
}

/// The difficulties (`menu_campaign_skill`, default 1): value and title.
pub const DIFFICULTIES: [(i32, &str); 5] = [(-1, "Easiest"), (0, "Easy"), (1, "Medium"), (2, "Hard"), (3, "Insane")];

/// The progress file the game's server writes in its data folder.
pub const PROGRESS_FILE: &str = "campaign.cfg";

/// Whether `campaign` was won to its end (`g_campaignNAME_won 1`, saved as
/// its last level is won) in `progress`.
pub fn won(campaign: &Campaign, progress: &std::collections::BTreeMap<String, String>) -> bool {
    progress.get(&format!("g_campaign{}_won", campaign.name)).and_then(|v| v.parse::<f32>().ok()).is_some_and(|v| v != 0.0)
}

/// Progress saved in [`PROGRESS_FILE`] (`campaign_init`): the `set NAME
/// VALUE` lines whose NAME starts with `g_campaign` and ends with
/// `_index` or `_won`, later lines winning.
pub fn read_progress(text: &str) -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    for line in text.lines() {
        let words: Vec<&str> = line.split_whitespace().map(|w| w.trim_matches('"')).collect();
        if let ["set", name, value] = words[..] {
            if name.starts_with("g_campaign") && (name.ends_with("_index") || name.ends_with("_won")) {
                out.insert(name.to_string(), value.to_string());
            }
        }
    }
    out
}

/// `g_campaignNAME_index`: the cvar holding the first level not won yet.
pub fn index_cvar(campaign: &str) -> String {
    format!("g_campaign{campaign}_index")
}

/// The level reached in `campaign` from `progress`: the first not won,
/// bounded by the level count (all won).
pub fn reached(campaign: &Campaign, progress: &std::collections::BTreeMap<String, String>) -> usize {
    let n = progress.get(&index_cvar(campaign.name)).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
    (n.max(0.0) as usize).min(campaign.levels.len())
}

/// The levels the tab lists: those won, the one reached and the next
/// (`min(index + 2, entries)`, later ones shown as "???").
pub fn listed(campaign: &Campaign, reached: usize) -> usize {
    (reached + 2).min(campaign.levels.len())
}

/// What starts level `level` of `campaign` on the server
/// (`campaign_setup_cvars_only`).
#[derive(Clone, Debug, PartialEq)]
pub struct Start {
    pub campaign: &'static Campaign,
    pub level: usize,
    /// `g_campaign_skill` from `menu_campaign_skill`.
    pub difficulty: i32,
    /// [`reached`] in the saved progress: the server advances it, and
    /// writes it to its `campaign.cfg`, when the level reached is won.
    pub reached: usize,
}

impl Start {
    /// The level played.
    pub fn level(&self) -> &'static Level {
        &self.campaign.levels[self.level]
    }

    /// `maxplayers`: the bots and the player (the dedicated server takes
    /// network players with one slot too), so a level without bots saves
    /// games a one-slot `load` takes back, as Rexuiz's own.
    pub fn max_players(&self) -> u32 {
        self.level().bots + 1
    }

    /// The config lines after the player's cvars; the server's campaign
    /// code reads them at the level's start.
    pub fn config(&self) -> String {
        let l = self.level();
        format!(
            "set g_campaign 1\nset _campaign_name \"{}\"\nset _campaign_index {}\nset _gametype {}\nset g_campaign_skill {}\nset {} {}\nset skill 4\n",
            self.campaign.name,
            self.level,
            l.game_type,
            self.difficulty,
            index_cvar(self.campaign.name),
            self.reached
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_campaigns_are_the_games() {
        let counts: Vec<usize> = CAMPAIGNS.iter().map(|c| c.levels.len()).collect();
        assert_eq!(counts, [5, 13, 33, 8]);
        let training = find("rexuiz");
        assert_eq!(training.levels[5].map, "skyway");
        assert_eq!(training.levels[5].settings, "g_profile minsta");
        assert!(training.levels[1].text.contains("\n\nFirst"));
        assert_eq!(find("nothing").name, "rexclassic");
        // Every level's game type is one the server knows.
        for c in CAMPAIGNS {
            for l in c.levels {
                assert!(l.game_type == "single" || crate::server::game_type(l.game_type).is_some(), "{}", l.game_type);
            }
        }
    }

    #[test]
    fn progress_and_start() {
        let p = read_progress("set g_campaignrexuiz_index 3\nset other 1\nset g_campaignrexuiz_won 0\nseta g_campaignx_index 9\nset g_campaignrexuiz_index 4\n");
        assert_eq!(p.len(), 2);
        let training = find("rexuiz");
        assert_eq!(reached(training, &p), 4);
        assert_eq!(listed(training, 4), 6);
        assert_eq!(reached(find("spdemo"), &p), 0);
        assert_eq!(listed(find("rexclassic"), 99), 5);
        let start = Start { campaign: training, level: 2, difficulty: 1, reached: 4 };
        assert_eq!(start.max_players(), 3);
        let text = start.config();
        assert!(text.contains("set _campaign_name \"rexuiz\"\nset _campaign_index 2\nset _gametype dm\nset g_campaign_skill 1\nset g_campaignrexuiz_index 4\n"));
        assert_eq!(Start { campaign: find("rexclassic"), level: 0, difficulty: 0, reached: 0 }.max_players(), 1);
    }
}
