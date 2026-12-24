//! Player/Bedwars stats model, ratio maths, prestige tiers, XP curve.
//! Parsing is from the raw Hypixel API v2 `/player` JSON value; every
//! missing field becomes 0/None rather than an invented number, and the
//! UI shows "—" for genuinely unknown values.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Mode {
    Overall,
    Solo,
    Doubles,
    Threes,
    Fours,
    FourVFour,
}

impl Mode {
    pub const ALL: [Mode; 6] = [
        Mode::Overall,
        Mode::Solo,
        Mode::Doubles,
        Mode::Threes,
        Mode::Fours,
        Mode::FourVFour,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Mode::Overall => "Overall",
            Mode::Solo => "Solo",
            Mode::Doubles => "Doubles",
            Mode::Threes => "3s",
            Mode::Fours => "4s",
            Mode::FourVFour => "4v4",
        }
    }

    /// Hypixel stats.Bedwars key prefix for this mode.
    pub fn prefix(self) -> &'static str {
        match self {
            Mode::Overall => "",
            Mode::Solo => "eight_one_",
            Mode::Doubles => "eight_two_",
            Mode::Threes => "four_three_",
            Mode::Fours => "four_four_",
            Mode::FourVFour => "two_four_",
        }
    }

    pub fn index(self) -> usize {
        Mode::ALL.iter().position(|m| *m == self).unwrap_or(0)
    }
}

impl Default for Mode {
    fn default() -> Self {
        Mode::Overall
    }
}

#[derive(Clone, Copy, Default, Debug, Serialize, Deserialize)]
pub struct ModeStats {
    pub wins: u64,
    pub losses: u64,
    pub final_kills: u64,
    pub final_deaths: u64,
    pub kills: u64,
    pub deaths: u64,
    pub beds_broken: u64,
    pub beds_lost: u64,
    pub winstreak: u64,
    pub games_played: u64,
}

/// Ratio with honest zero handling: x/0 with x>0 is shown as x (the usual
/// overlay convention) but flagged via `ratio_is_infinite` callers if they
/// care; 0/0 is 0. Never NaN/inf, so sorting stays sane.
pub fn ratio(num: u64, den: u64) -> f64 {
    if den == 0 {
        if num == 0 {
            0.0
        } else {
            num as f64
        }
    } else {
        num as f64 / den as f64
    }
}

impl ModeStats {
    pub fn fkdr(&self) -> f64 {
        ratio(self.final_kills, self.final_deaths)
    }
    pub fn wlr(&self) -> f64 {
        ratio(self.wins, self.losses)
    }
    pub fn bblr(&self) -> f64 {
        ratio(self.beds_broken, self.beds_lost)
    }
    pub fn kdr(&self) -> f64 {
        ratio(self.kills, self.deaths)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlayerStats {
    pub name: String,
    /// Dashed UUID ("" if unknown, e.g. demo rows).
    pub uuid: String,
    /// e.g. "MVP+", "VIP", "" for default rank.
    pub rank_label: String,
    /// Minecraft colour name for the rank, e.g. "gold", "aqua".
    pub rank_color: String,
    pub network_level: f64,
    pub star: u32,
    pub bw_experience: u64,
    pub coins: u64,
    pub first_login_ms: Option<i64>,
    pub last_login_ms: Option<i64>,
    pub last_logout_ms: Option<i64>,
    pub modes: [ModeStats; 6],
    /// True only for the clearly-labelled demo fixtures.
    #[serde(default)]
    pub is_demo: bool,
}

impl PlayerStats {
    pub fn mode(&self, mode: Mode) -> &ModeStats {
        &self.modes[mode.index()]
    }

    /// Index = star * FKDR^2 / 10 (community formula).
    pub fn index(&self, mode: Mode) -> f64 {
        let fkdr = self.mode(mode).fkdr();
        self.star as f64 * fkdr * fkdr / 10.0
    }

    /// Seconds since login if the player appears to be online
    /// (lastLogin >= lastLogout), else None.
    pub fn session_seconds(&self, now_ms: i64) -> Option<i64> {
        let login = self.last_login_ms?;
        if let Some(logout) = self.last_logout_ms {
            if logout > login {
                return None;
            }
        }
        let secs = (now_ms - login) / 1000;
        if secs < 0 {
            None
        } else {
            Some(secs)
        }
    }
}

fn get_u64(v: &Value, key: &str) -> u64 {
    v.get(key).and_then(|x| x.as_u64()).unwrap_or(0)
}

fn get_i64(v: &Value, key: &str) -> Option<i64> {
    v.get(key).and_then(|x| x.as_i64())
}

fn parse_mode(bw: &Value, mode: Mode) -> ModeStats {
    let p = mode.prefix();
    let k = |suffix: &str| format!("{p}{suffix}");
    ModeStats {
        wins: get_u64(bw, &k("wins_bedwars")),
        losses: get_u64(bw, &k("losses_bedwars")),
        final_kills: get_u64(bw, &k("final_kills_bedwars")),
        final_deaths: get_u64(bw, &k("final_deaths_bedwars")),
        kills: get_u64(bw, &k("kills_bedwars")),
        deaths: get_u64(bw, &k("deaths_bedwars")),
        beds_broken: get_u64(bw, &k("beds_broken_bedwars")),
        beds_lost: get_u64(bw, &k("beds_lost_bedwars")),
        // Overall winstreak key is plain "winstreak"; per-mode keys are
        // "<prefix>winstreak" (e.g. eight_one_winstreak).
        winstreak: get_u64(bw, &k("winstreak")),
        games_played: get_u64(bw, &k("games_played_bedwars")),
    }
}

/// Hypixel network level from networkExp.
pub fn network_level(exp: f64) -> f64 {
    ((2.0 * exp + 30625.0).sqrt() / 50.0) - 2.5
}

/// Rank label/colour from the player object's rank fields.
fn parse_rank(player: &Value) -> (String, String) {
    let s = |key: &str| {
        player
            .get(key)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };
    let monthly = s("monthlyPackageRank");
    let new_package = s("newPackageRank");
    let package = s("packageRank");
    let rank = s("rank");

    // Staff / special ranks first.
    match rank.as_str() {
        "YOUTUBER" => return ("YOUTUBE".into(), "red".into()),
        "ADMIN" | "GAME_MASTER" | "MODERATOR" | "HELPER" => {
            return (rank.replace('_', " "), "dark_red".into())
        }
        _ => {}
    }
    if monthly == "SUPERSTAR" {
        // MVP++ ; plus colour is in rankPlusColor, base is gold.
        return ("MVP++".into(), "gold".into());
    }
    let pkg = if !new_package.is_empty() && new_package != "NONE" {
        new_package.as_str()
    } else {
        package.as_str()
    };
    match pkg {
        "MVP_PLUS" => ("MVP+".into(), "aqua".into()),
        "MVP" => ("MVP".into(), "aqua".into()),
        "VIP_PLUS" => ("VIP+".into(), "green".into()),
        "VIP" => ("VIP".into(), "green".into()),
        _ => (String::new(), "gray".into()),
    }
}

/// Parse a Hypixel API v2 player object. `fallback_name`/`uuid` come from
/// the Mojang lookup. Returns None only if the value is not an object.
pub fn parse_player(player: &Value, fallback_name: &str, uuid: &str) -> Option<PlayerStats> {
    if !player.is_object() {
        return None;
    }
    let name = player
        .get("displayname")
        .and_then(|v| v.as_str())
        .unwrap_or(fallback_name)
        .to_string();
    let (rank_label, rank_color) = parse_rank(player);
    let exp = player
        .get("networkExp")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let star = player
        .get("achievements")
        .and_then(|a| a.get("bedwars_level"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as u32;
    let bw = player
        .get("stats")
        .and_then(|s| s.get("Bedwars"))
        .cloned()
        .unwrap_or(Value::Null);

    let mut modes = [ModeStats::default(); 6];
    for mode in Mode::ALL {
        modes[mode.index()] = parse_mode(&bw, mode);
    }

    Some(PlayerStats {
        name,
        uuid: uuid.to_string(),
        rank_label,
        rank_color,
        network_level: network_level(exp),
        star,
        bw_experience: get_u64(&bw, "Experience"),
        coins: get_u64(&bw, "coins"),
        first_login_ms: get_i64(player, "firstLogin"),
        last_login_ms: get_i64(player, "lastLogin"),
        last_logout_ms: get_i64(player, "lastLogout"),
        modes,
        is_demo: false,
    })
}

// ---------------------------------------------------------------- prestige

/// Prestige tier for a star count: (name, RGB). 1000+ prestiges are
/// multi-colour in game; we use a single accent colour and note that in
/// the README/UI tooltip rather than faking the rainbow per-digit.
pub fn prestige(star: u32) -> (&'static str, [u8; 3]) {
    match star {
        0..=99 => ("Stone", [170, 170, 170]),
        100..=199 => ("Iron", [255, 255, 255]),
        200..=299 => ("Gold", [255, 170, 0]),
        300..=399 => ("Diamond", [85, 255, 255]),
        400..=499 => ("Emerald", [0, 170, 0]),
        500..=599 => ("Sapphire", [0, 170, 170]),
        600..=699 => ("Ruby", [170, 0, 0]),
        700..=799 => ("Crystal", [255, 85, 255]),
        800..=899 => ("Opal", [85, 85, 255]),
        900..=999 => ("Amethyst", [170, 0, 170]),
        1000..=1099 => ("Rainbow", [255, 85, 85]),
        1100..=1199 => ("Iron Prime", [220, 220, 220]),
        1200..=1299 => ("Gold Prime", [255, 200, 60]),
        1300..=1399 => ("Diamond Prime", [120, 230, 255]),
        1400..=1499 => ("Emerald Prime", [60, 200, 90]),
        1500..=1599 => ("Sapphire Prime", [60, 200, 200]),
        1600..=1699 => ("Ruby Prime", [220, 60, 60]),
        1700..=1799 => ("Crystal Prime", [255, 130, 255]),
        1800..=1899 => ("Opal Prime", [130, 130, 255]),
        1900..=1999 => ("Amethyst Prime", [200, 80, 220]),
        _ => ("Mirror / beyond", [255, 215, 130]),
    }
}

// ---------------------------------------------------------------- XP curve

/// XP to go from star `s` to `s+1` within a prestige: the first four
/// stars of each prestige cost 500/1000/2000/3500, the rest 5000.
pub fn xp_for_star(star_in_prestige: u32) -> u64 {
    match star_in_prestige % 100 {
        0 => 500,
        1 => 1000,
        2 => 2000,
        3 => 3500,
        _ => 5000,
    }
}

/// Total XP in one prestige (100 stars): 7000 + 96*5000.
pub const XP_PER_PRESTIGE: u64 = 487_000;

/// From total Bedwars Experience: (computed star, xp into current star,
/// xp needed for next star).
pub fn star_progress(total_xp: u64) -> (u32, u64, u64) {
    let prestiges = (total_xp / XP_PER_PRESTIGE) as u32;
    let mut remaining = total_xp % XP_PER_PRESTIGE;
    let mut star_in_prestige: u32 = 0;
    loop {
        let need = xp_for_star(star_in_prestige);
        if remaining < need {
            return (prestiges * 100 + star_in_prestige, remaining, need);
        }
        remaining -= need;
        star_in_prestige += 1;
    }
}

/// Finals needed (with no further final deaths) to reach the next whole
/// FKDR. None when final_deaths == 0 (already unbounded).
pub fn finals_to_next_fkdr(final_kills: u64, final_deaths: u64) -> Option<u64> {
    if final_deaths == 0 {
        return None;
    }
    let fkdr = final_kills as f64 / final_deaths as f64;
    let target = fkdr.floor() + 1.0;
    let needed_total = (target * final_deaths as f64).ceil() as u64;
    Some(needed_total.saturating_sub(final_kills))
}

/// Format a duration in seconds compactly: 45s, 12m, 2h05m, 3d4h.
pub fn format_duration(secs: i64) -> String {
    if secs < 0 {
        return "—".to_string();
    }
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m", secs / 60)
    } else if secs < 86_400 {
        format!("{}h{:02}m", secs / 3600, (secs % 3600) / 60)
    } else {
        format!("{}d{}h", secs / 86_400, (secs % 86_400) / 3600)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ratios_and_zero_denominators() {
        assert_eq!(ratio(10, 4), 2.5);
        assert_eq!(ratio(0, 0), 0.0);
        assert_eq!(ratio(7, 0), 7.0);
        assert_eq!(ratio(0, 5), 0.0);
        let m = ModeStats {
            final_kills: 100,
            final_deaths: 25,
            wins: 30,
            losses: 10,
            beds_broken: 40,
            beds_lost: 20,
            kills: 90,
            deaths: 60,
            ..Default::default()
        };
        assert_eq!(m.fkdr(), 4.0);
        assert_eq!(m.wlr(), 3.0);
        assert_eq!(m.bblr(), 2.0);
        assert_eq!(m.kdr(), 1.5);
    }

    #[test]
    fn prestige_tiers() {
        assert_eq!(prestige(0).0, "Stone");
        assert_eq!(prestige(99).0, "Stone");
        assert_eq!(prestige(100).0, "Iron");
        assert_eq!(prestige(250).0, "Gold");
        assert_eq!(prestige(300).0, "Diamond");
        assert_eq!(prestige(499).0, "Emerald");
        assert_eq!(prestige(500).0, "Sapphire");
        assert_eq!(prestige(600).0, "Ruby");
        assert_eq!(prestige(700).0, "Crystal");
        assert_eq!(prestige(800).0, "Opal");
        assert_eq!(prestige(900).0, "Amethyst");
        assert_eq!(prestige(1000).0, "Rainbow");
        assert_eq!(prestige(2500).0, "Mirror / beyond");
    }

    #[test]
    fn xp_curve_and_star_progress() {
        assert_eq!(star_progress(0), (0, 0, 500));
        assert_eq!(star_progress(499), (0, 499, 500));
        assert_eq!(star_progress(500), (1, 0, 1000));
        assert_eq!(star_progress(1500), (2, 0, 2000));
        assert_eq!(star_progress(3500), (3, 0, 3500));
        assert_eq!(star_progress(7000), (4, 0, 5000));
        assert_eq!(star_progress(12_000), (5, 0, 5000));
        // One full prestige lands exactly on star 100, next costs 500.
        assert_eq!(star_progress(XP_PER_PRESTIGE), (100, 0, 500));
        assert_eq!(star_progress(XP_PER_PRESTIGE + 250), (100, 250, 500));
        assert_eq!(star_progress(2 * XP_PER_PRESTIGE + 7000), (204, 0, 5000));
    }

    #[test]
    fn finals_to_next_whole_fkdr() {
        // 90/50 = 1.8 -> need 100 finals for 2.0, so 10 more.
        assert_eq!(finals_to_next_fkdr(90, 50), Some(10));
        // Exactly 2.0 -> next whole is 3.0.
        assert_eq!(finals_to_next_fkdr(100, 50), Some(50));
        // 0 finals, 10 deaths -> 10 to reach 1.0.
        assert_eq!(finals_to_next_fkdr(0, 10), Some(10));
        assert_eq!(finals_to_next_fkdr(5, 0), None);
    }

    #[test]
    fn parse_player_fixture() {
        let player = json!({
            "displayname": "DemoSteve",
            "newPackageRank": "MVP_PLUS",
            "networkExp": 1234567.0,
            "firstLogin": 1_600_000_000_000i64,
            "lastLogin": 1_700_000_000_000i64,
            "lastLogout": 1_699_000_000_000i64,
            "achievements": { "bedwars_level": 312 },
            "stats": { "Bedwars": {
                "coins": 9999,
                "Experience": 1_600_000,
                "wins_bedwars": 1000, "losses_bedwars": 500,
                "final_kills_bedwars": 3000, "final_deaths_bedwars": 1000,
                "kills_bedwars": 4000, "deaths_bedwars": 5000,
                "beds_broken_bedwars": 1500, "beds_lost_bedwars": 750,
                "winstreak": 7, "games_played_bedwars": 1600,
                "eight_one_wins_bedwars": 100, "eight_one_losses_bedwars": 200,
                "eight_one_final_kills_bedwars": 300,
                "eight_one_final_deaths_bedwars": 200,
                "eight_one_winstreak": 2,
                "two_four_wins_bedwars": 55
            }}
        });
        let p = parse_player(&player, "fallback", "uuid-123").unwrap();
        assert_eq!(p.name, "DemoSteve");
        assert_eq!(p.rank_label, "MVP+");
        assert_eq!(p.star, 312);
        assert_eq!(p.mode(Mode::Overall).fkdr(), 3.0);
        assert_eq!(p.mode(Mode::Solo).wins, 100);
        assert_eq!(p.mode(Mode::Solo).winstreak, 2);
        assert_eq!(p.mode(Mode::FourVFour).wins, 55);
        assert_eq!(p.mode(Mode::Doubles).wins, 0);
        // Index = 312 * 3^2 / 10
        assert!((p.index(Mode::Overall) - 280.8).abs() < 0.001);
        // Online: lastLogin after lastLogout.
        let now = 1_700_000_000_000i64 + 30 * 60 * 1000;
        assert_eq!(p.session_seconds(now), Some(1800));
        assert!(p.network_level > 25.0 && p.network_level < 35.0);
    }

    #[test]
    fn session_none_when_logged_out() {
        let player = json!({
            "displayname": "X",
            "lastLogin": 1000,
            "lastLogout": 2000,
            "stats": { "Bedwars": {} }
        });
        let p = parse_player(&player, "X", "").unwrap();
        assert_eq!(p.session_seconds(10_000_000), None);
        assert_eq!(format_duration(45), "45s");
        assert_eq!(format_duration(12 * 60), "12m");
        assert_eq!(format_duration(2 * 3600 + 5 * 60), "2h05m");
    }
}
