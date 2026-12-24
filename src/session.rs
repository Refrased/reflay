//! Self session stats: snapshot your own overall stats, then diff
//! against later refreshes (Abyss / 25karma / Shmeado style session
//! tracking). The snapshot persists in the config dir so restarting
//! the overlay keeps the session; it carries a timestamp and can be
//! reset any time.

use serde::{Deserialize, Serialize};

use crate::stats::{finals_to_next_fkdr, ratio, star_progress, Mode, PlayerStats};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionSnapshot {
    pub ign: String,
    pub taken_at_ms: i64,
    pub star: u32,
    pub bw_experience: u64,
    pub wins: u64,
    pub losses: u64,
    pub final_kills: u64,
    pub final_deaths: u64,
    pub kills: u64,
    pub deaths: u64,
    pub beds_broken: u64,
    pub beds_lost: u64,
    pub games_played: u64,
}

impl SessionSnapshot {
    pub fn from_player(p: &PlayerStats, now_ms: i64) -> SessionSnapshot {
        let m = p.mode(Mode::Overall);
        SessionSnapshot {
            ign: p.name.clone(),
            taken_at_ms: now_ms,
            star: p.star,
            bw_experience: p.bw_experience,
            wins: m.wins,
            losses: m.losses,
            final_kills: m.final_kills,
            final_deaths: m.final_deaths,
            kills: m.kills,
            deaths: m.deaths,
            beds_broken: m.beds_broken,
            beds_lost: m.beds_lost,
            games_played: m.games_played,
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let dir = crate::config::config_dir();
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(crate::config::session_path(), text).map_err(|e| e.to_string())
    }

    pub fn load() -> Option<SessionSnapshot> {
        let text = std::fs::read_to_string(crate::config::session_path()).ok()?;
        serde_json::from_str(&text).ok()
    }

    pub fn delete_saved() {
        let _ = std::fs::remove_file(crate::config::session_path());
    }
}

#[derive(Clone, Debug, Default)]
pub struct SessionDiff {
    pub wins: i64,
    pub losses: i64,
    pub final_kills: i64,
    pub final_deaths: i64,
    pub kills: i64,
    pub deaths: i64,
    pub beds_broken: i64,
    pub beds_lost: i64,
    pub games: i64,
    pub xp_gained: i64,
    pub stars_gained: i64,
}

impl SessionDiff {
    pub fn session_fkdr(&self) -> f64 {
        ratio(
            self.final_kills.max(0) as u64,
            self.final_deaths.max(0) as u64,
        )
    }
    pub fn session_wlr(&self) -> f64 {
        ratio(self.wins.max(0) as u64, self.losses.max(0) as u64)
    }
    pub fn session_bblr(&self) -> f64 {
        ratio(
            self.beds_broken.max(0) as u64,
            self.beds_lost.max(0) as u64,
        )
    }
    /// Normal (non-final) kill/death ratio for the session. Zero
    /// deaths -> ratio() returns kills as-is (0 kills -> 0.0), same
    /// honest handling as FKDR/WLR/BBLR.
    pub fn session_kdr(&self) -> f64 {
        ratio(self.kills.max(0) as u64, self.deaths.max(0) as u64)
    }
}

fn delta(now: u64, then: u64) -> i64 {
    now as i64 - then as i64
}

pub fn diff(snapshot: &SessionSnapshot, current: &PlayerStats) -> SessionDiff {
    let m = current.mode(Mode::Overall);
    SessionDiff {
        wins: delta(m.wins, snapshot.wins),
        losses: delta(m.losses, snapshot.losses),
        final_kills: delta(m.final_kills, snapshot.final_kills),
        final_deaths: delta(m.final_deaths, snapshot.final_deaths),
        kills: delta(m.kills, snapshot.kills),
        deaths: delta(m.deaths, snapshot.deaths),
        beds_broken: delta(m.beds_broken, snapshot.beds_broken),
        beds_lost: delta(m.beds_lost, snapshot.beds_lost),
        games: delta(m.games_played, snapshot.games_played),
        xp_gained: delta(current.bw_experience, snapshot.bw_experience),
        stars_gained: current.star as i64 - snapshot.star as i64,
    }
}

/// Star progress for the session panel: (into, needed, fraction).
pub fn progress(current: &PlayerStats) -> (u64, u64, f32) {
    let (_star, into, needed) = star_progress(current.bw_experience);
    let frac = if needed == 0 {
        0.0
    } else {
        into as f32 / needed as f32
    };
    (into, needed, frac.clamp(0.0, 1.0))
}

pub fn finals_needed(current: &PlayerStats) -> Option<u64> {
    let m = current.mode(Mode::Overall);
    finals_to_next_fkdr(m.final_kills, m.final_deaths)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::ModeStats;

    fn player(wins: u64, losses: u64, fk: u64, fd: u64, beds: u64, beds_lost: u64) -> PlayerStats {
        let mut modes = [ModeStats::default(); 6];
        modes[0] = ModeStats {
            wins,
            losses,
            final_kills: fk,
            final_deaths: fd,
            kills: fk * 2,
            deaths: fd * 3,
            beds_broken: beds,
            beds_lost,
            winstreak: 3,
            games_played: wins + losses,
        };
        PlayerStats {
            name: "refrased".into(),
            uuid: String::new(),
            rank_label: String::new(),
            rank_color: "gray".into(),
            network_level: 42.0,
            star: 123,
            bw_experience: 700_000,
            coins: 0,
            first_login_ms: None,
            last_login_ms: None,
            last_logout_ms: None,
            modes,
            is_demo: true,
        }
    }

    #[test]
    fn session_diff_and_ratios() {
        let start = player(100, 50, 300, 100, 150, 60);
        let snap = SessionSnapshot::from_player(&start, 1_000);
        let mut now = player(106, 52, 330, 105, 162, 63);
        now.bw_experience += 12_500;
        now.star += 2;

        let d = diff(&snap, &now);
        assert_eq!(d.wins, 6);
        assert_eq!(d.losses, 2);
        assert_eq!(d.final_kills, 30);
        assert_eq!(d.final_deaths, 5);
        // Fixture: kills = finals*2, deaths = final_deaths*3.
        assert_eq!(d.kills, 60);
        assert_eq!(d.deaths, 15);
        assert_eq!(d.beds_broken, 12);
        assert_eq!(d.games, 8);
        assert_eq!(d.xp_gained, 12_500);
        assert_eq!(d.stars_gained, 2);
        assert_eq!(d.session_fkdr(), 6.0);
        assert_eq!(d.session_wlr(), 3.0);
        assert_eq!(d.session_bblr(), 4.0);
        assert_eq!(d.session_kdr(), 4.0);

        // Zero handling: no kills/deaths yet -> 0.0, kills with no
        // deaths -> kills as-is (never NaN/inf in the UI).
        let empty = SessionDiff::default();
        assert_eq!(empty.session_kdr(), 0.0);
        let flawless = SessionDiff {
            kills: 7,
            deaths: 0,
            ..Default::default()
        };
        assert_eq!(flawless.session_kdr(), 7.0);
    }

    #[test]
    fn snapshot_serde_round_trip() {
        let snap = SessionSnapshot::from_player(&player(1, 2, 3, 4, 5, 6), 42);
        let json = serde_json::to_string(&snap).unwrap();
        let back: SessionSnapshot = serde_json::from_str(&json).unwrap();
        assert_eq!(back.ign, "refrased");
        assert_eq!(back.taken_at_ms, 42);
        assert_eq!(back.final_kills, 3);
    }

    #[test]
    fn finals_needed_uses_overall() {
        // 330 finals / 105 deaths = 3.14 FKDR; 4.0 needs 420 finals.
        let p = player(0, 0, 330, 105, 0, 0);
        assert_eq!(finals_needed(&p), Some(90));
    }
}
