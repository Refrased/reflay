//! Clearly-labelled demo fixtures so the UI can be previewed without an
//! API key or a log file. Names are invented and prefixed "Demo"; rows
//! carry is_demo=true, are never cached, and never touch session stats.

use crate::api::now_ms;
use crate::stats::{ModeStats, PlayerStats};

fn mode(
    wins: u64,
    losses: u64,
    fk: u64,
    fd: u64,
    beds: u64,
    beds_lost: u64,
    ws: u64,
) -> ModeStats {
    ModeStats {
        wins,
        losses,
        final_kills: fk,
        final_deaths: fd,
        kills: fk + wins,
        deaths: fd * 2 + losses,
        beds_broken: beds,
        beds_lost,
        winstreak: ws,
        games_played: wins + losses,
    }
}

fn player(
    name: &str,
    rank: &str,
    rank_color: &str,
    star: u32,
    network_level: f64,
    overall: ModeStats,
    session_minutes_ago: Option<i64>,
) -> PlayerStats {
    let now = now_ms();
    let mut modes = [ModeStats::default(); 6];
    modes[0] = overall;
    // Plausible per-mode slices of the overall numbers.
    modes[1] = mode(
        overall.wins / 5,
        overall.losses / 3,
        overall.final_kills / 5,
        overall.final_deaths / 3,
        overall.beds_broken / 4,
        overall.beds_lost / 3,
        overall.winstreak / 2,
    );
    modes[2] = mode(
        overall.wins / 2,
        overall.losses / 2,
        overall.final_kills / 2,
        overall.final_deaths / 2,
        overall.beds_broken / 2,
        overall.beds_lost / 2,
        overall.winstreak,
    );
    modes[3] = mode(
        overall.wins / 6,
        overall.losses / 6,
        overall.final_kills / 6,
        overall.final_deaths / 6,
        overall.beds_broken / 6,
        overall.beds_lost / 6,
        0,
    );
    modes[4] = mode(
        overall.wins / 4,
        overall.losses / 4,
        overall.final_kills / 4,
        overall.final_deaths / 4,
        overall.beds_broken / 4,
        overall.beds_lost / 4,
        overall.winstreak / 3,
    );
    modes[5] = mode(
        overall.wins / 10,
        overall.losses / 10,
        overall.final_kills / 10,
        overall.final_deaths / 10,
        overall.beds_broken / 10,
        overall.beds_lost / 10,
        0,
    );
    PlayerStats {
        name: name.to_string(),
        uuid: String::new(),
        rank_label: rank.to_string(),
        rank_color: rank_color.to_string(),
        network_level,
        star,
        bw_experience: star as u64 * 4870,
        coins: 123_456,
        first_login_ms: Some(now - 900 * 86_400_000),
        last_login_ms: session_minutes_ago.map(|m| now - m * 60_000),
        last_logout_ms: Some(now - 86_400_000),
        modes,
        is_demo: true,
    }
}

pub fn demo_players() -> Vec<PlayerStats> {
    vec![
        // The alt-shaped threat: low star, huge FKDR, just logged in.
        player(
            "DemoAltSniper",
            "",
            "gray",
            34,
            18.0,
            mode(210, 190, 1680, 210, 640, 300, 12),
            Some(6),
        ),
        // High-star veteran.
        player(
            "DemoVeteran",
            "MVP++",
            "gold",
            812,
            210.0,
            mode(9200, 3100, 28400, 5200, 11900, 3400, 4),
            Some(140),
        ),
        // Solid regular.
        player(
            "DemoRegular",
            "MVP+",
            "aqua",
            267,
            96.0,
            mode(2100, 1400, 5400, 1800, 2900, 1300, 2),
            Some(55),
        ),
        // Casual.
        player(
            "DemoCasual",
            "VIP",
            "green",
            88,
            41.0,
            mode(320, 610, 540, 720, 380, 590, 0),
            Some(25),
        ),
        // Brand new.
        player(
            "DemoNewbie",
            "",
            "gray",
            7,
            9.0,
            mode(3, 41, 9, 44, 4, 40, 0),
            Some(11),
        ),
        // Winstreak grinder.
        player(
            "DemoStreaker",
            "MVP+",
            "aqua",
            445,
            132.0,
            mode(4800, 1500, 13200, 2900, 6100, 1700, 27),
            Some(190),
        ),
        // Doubles main shape.
        player(
            "DemoDoublesMain",
            "VIP+",
            "green",
            156,
            63.0,
            mode(1250, 700, 2600, 980, 1500, 640, 1),
            Some(38),
        ),
        // Low FKDR, high star (star carried by playtime).
        player(
            "DemoGrinder",
            "MVP",
            "aqua",
            590,
            158.0,
            mode(3900, 4200, 6100, 5900, 4200, 4300, 0),
            Some(75),
        ),
    ]
}
