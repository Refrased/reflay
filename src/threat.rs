//! REFLAY's own transparent "threat score" heuristic (0-100).
//!
//! This is NOT Cubelify data and does not use anyone else's database.
//! It is a simple, documented, additive score over public Hypixel stats
//! so the user can see exactly why a row is highlighted. Every factor
//! that contributes is returned in the breakdown for the tooltip.

use crate::stats::{Mode, PlayerStats};

#[derive(Clone, Debug)]
pub struct ThreatScore {
    /// 0..=100
    pub value: f32,
    /// (factor label, points) for every factor that fired.
    pub breakdown: Vec<(String, f32)>,
}

impl ThreatScore {
    pub fn tooltip(&self) -> String {
        if self.breakdown.is_empty() {
            return "Threat score: no risk factors fired.\n(REFLAY heuristic over public stats, not a sniper database.)"
                .to_string();
        }
        let mut s = String::from("Threat score breakdown (REFLAY heuristic):\n");
        for (label, pts) in &self.breakdown {
            s.push_str(&format!("  +{pts:.0}  {label}\n"));
        }
        s.push_str("Heuristic over public stats only — not proof of sniping.");
        s
    }
}

/// Inputs that are not part of PlayerStats.
#[derive(Clone, Copy, Default)]
pub struct ThreatInputs {
    /// No Mojang/Hypixel record (possible nick / alt).
    pub nicked: bool,
    /// User's own custom tag for this player contains "sniper".
    pub custom_sniper_tag: bool,
    /// Current time, ms since epoch, for session-age factor.
    pub now_ms: i64,
}

pub fn threat_score(player: &PlayerStats, mode: Mode, inputs: ThreatInputs) -> ThreatScore {
    if inputs.custom_sniper_tag {
        return ThreatScore {
            value: 100.0,
            breakdown: vec![("Your custom SNIPER tag".to_string(), 100.0)],
        };
    }
    if inputs.nicked {
        return ThreatScore {
            value: 65.0,
            breakdown: vec![(
                "No Mojang/Hypixel record (nicked or unknown)".to_string(),
                65.0,
            )],
        };
    }

    let m = player.mode(mode);
    let overall = player.mode(Mode::Overall);
    let fkdr = m.fkdr();
    let wlr = m.wlr();
    let mut breakdown: Vec<(String, f32)> = Vec::new();
    let mut add = |label: String, pts: f32| {
        if pts > 0.0 {
            breakdown.push((label, pts));
        }
    };

    // Raw FKDR strength.
    if fkdr >= 10.0 {
        add(format!("Very high FKDR ({fkdr:.1})"), 30.0);
    } else if fkdr >= 5.0 {
        add(format!("High FKDR ({fkdr:.1})"), 22.0);
    } else if fkdr >= 3.0 {
        add(format!("Strong FKDR ({fkdr:.1})"), 14.0);
    } else if fkdr >= 2.0 {
        add(format!("Above-average FKDR ({fkdr:.1})"), 7.0);
    }

    // Low star + high FKDR = likely alt / fresh account.
    if player.star < 50 && fkdr >= 2.0 {
        add(
            format!("Low star ({}★) with FKDR {fkdr:.1} — alt-like", player.star),
            25.0,
        );
    } else if player.star < 100 && fkdr >= 3.0 {
        add(
            format!("Under 100★ ({}) with FKDR {fkdr:.1}", player.star),
            15.0,
        );
    } else if player.star < 200 && fkdr >= 5.0 {
        add(
            format!("Under 200★ ({}) with FKDR {fkdr:.1}", player.star),
            8.0,
        );
    }

    // FKDR far above WLR: finals-focused account that doesn't convert
    // wins at the same rate (classic sniper/alt shape).
    if fkdr >= 3.0 && wlr > 0.0 && fkdr > wlr * 2.5 {
        add(
            format!("FKDR {fkdr:.1} >> WLR {wlr:.1} (finals-focused)"),
            15.0,
        );
    } else if fkdr >= 3.0 && wlr > 0.0 && fkdr > wlr * 1.8 {
        add(format!("FKDR {fkdr:.1} > WLR {wlr:.1} mismatch"), 8.0);
    }

    // Very short session: just logged in, possibly to snipe a queue.
    if let Some(secs) = player.session_seconds(inputs.now_ms) {
        if secs < 15 * 60 {
            add(
                format!("Logged in {}m ago (short session)", secs / 60),
                15.0,
            );
        } else if secs < 45 * 60 {
            add(format!("Logged in {}m ago", secs / 60), 8.0);
        }
    }

    // Winstreak (mode streak, falling back to overall).
    let ws = m.winstreak.max(if mode == Mode::Overall {
        0
    } else {
        overall.winstreak / 2
    });
    if ws >= 20 {
        add(format!("Winstreak {ws}"), 15.0);
    } else if ws >= 10 {
        add(format!("Winstreak {ws}"), 10.0);
    } else if ws >= 5 {
        add(format!("Winstreak {ws}"), 5.0);
    }

    // Few games, many finals.
    if overall.games_played > 0 && overall.games_played < 500 && overall.final_kills > 1000 {
        add(
            format!(
                "{} finals in only {} games",
                overall.final_kills, overall.games_played
            ),
            10.0,
        );
    } else if overall.games_played > 0
        && overall.games_played < 1000
        && overall.final_kills as f64 / overall.games_played as f64 > 2.0
    {
        add("Over 2 finals per game on a young account".to_string(), 6.0);
    }

    // Experienced high-star threat (not a sniper signal, a danger one).
    if player.star >= 500 && fkdr >= 5.0 {
        add(
            format!("{}★ veteran with FKDR {fkdr:.1}", player.star),
            10.0,
        );
    }

    let total: f32 = breakdown.iter().map(|(_, p)| *p).sum();
    ThreatScore {
        value: total.min(100.0),
        breakdown,
    }
}

/// Merge an optional custom anti-sniper score: the displayed score is
/// the MAX of REFLAY's heuristic and the custom source's value, and the
/// breakdown says so. (Documented behaviour; custom source can only
/// raise, never lower, the score.)
pub fn merge_custom(base: ThreatScore, custom_value: Option<f32>) -> ThreatScore {
    match custom_value {
        Some(v) if v > base.value => {
            let mut breakdown = base.breakdown;
            breakdown.push((format!("Custom anti-sniper source says {v:.0}"), v));
            ThreatScore {
                value: v.min(100.0),
                breakdown,
            }
        }
        _ => base,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::ModeStats;

    fn player(star: u32, fk: u64, fd: u64, wins: u64, losses: u64) -> PlayerStats {
        let mut modes = [ModeStats::default(); 6];
        modes[0] = ModeStats {
            wins,
            losses,
            final_kills: fk,
            final_deaths: fd,
            kills: fk,
            deaths: fd * 2,
            beds_broken: wins,
            beds_lost: losses,
            winstreak: 0,
            games_played: wins + losses,
        };
        PlayerStats {
            name: "Test".into(),
            uuid: String::new(),
            rank_label: String::new(),
            rank_color: "gray".into(),
            network_level: 10.0,
            star,
            bw_experience: 0,
            coins: 0,
            first_login_ms: None,
            last_login_ms: None,
            last_logout_ms: None,
            modes,
            is_demo: true,
        }
    }

    #[test]
    fn casual_player_scores_low() {
        // 150 star, FKDR 0.8, WLR 0.5 — nobody to fear.
        let p = player(150, 800, 1000, 400, 800);
        let s = threat_score(&p, Mode::Overall, ThreatInputs::default());
        assert!(s.value < 10.0, "got {}", s.value);
    }

    #[test]
    fn alt_like_player_scores_high() {
        // 30 star, FKDR 8, WLR 1.0 — textbook alt shape.
        let p = player(30, 800, 100, 200, 200);
        let s = threat_score(&p, Mode::Overall, ThreatInputs::default());
        assert!(s.value >= 60.0, "got {} {:?}", s.value, s.breakdown);
        assert!(!s.breakdown.is_empty());
    }

    #[test]
    fn monotonic_in_fkdr() {
        let low = player(80, 200, 100, 100, 100); // FKDR 2
        let mid = player(80, 400, 100, 100, 100); // FKDR 4
        let high = player(80, 900, 100, 100, 100); // FKDR 9
        let s = |p: &PlayerStats| threat_score(p, Mode::Overall, ThreatInputs::default()).value;
        assert!(s(&low) < s(&mid));
        assert!(s(&mid) < s(&high));
    }

    #[test]
    fn short_session_and_winstreak_raise_score() {
        let mut p = player(200, 600, 200, 300, 200); // FKDR 3
        let base = threat_score(&p, Mode::Overall, ThreatInputs::default()).value;

        let now = 1_700_000_000_000i64;
        p.last_login_ms = Some(now - 5 * 60 * 1000); // 5 minutes ago
        p.last_logout_ms = Some(now - 86_400_000);
        let with_session = threat_score(
            &p,
            Mode::Overall,
            ThreatInputs {
                now_ms: now,
                ..Default::default()
            },
        )
        .value;
        assert!(with_session > base);

        p.modes[0].winstreak = 25;
        let with_ws = threat_score(
            &p,
            Mode::Overall,
            ThreatInputs {
                now_ms: now,
                ..Default::default()
            },
        )
        .value;
        assert!(with_ws > with_session);
    }

    #[test]
    fn nicked_and_custom_tag() {
        let p = player(0, 0, 0, 0, 0);
        let nicked = threat_score(
            &p,
            Mode::Overall,
            ThreatInputs {
                nicked: true,
                ..Default::default()
            },
        );
        assert_eq!(nicked.value, 65.0);
        let tagged = threat_score(
            &p,
            Mode::Overall,
            ThreatInputs {
                custom_sniper_tag: true,
                ..Default::default()
            },
        );
        assert_eq!(tagged.value, 100.0);
    }

    #[test]
    fn custom_merge_takes_max() {
        let base = ThreatScore {
            value: 40.0,
            breakdown: vec![],
        };
        assert_eq!(merge_custom(base.clone(), Some(85.0)).value, 85.0);
        assert_eq!(merge_custom(base.clone(), Some(10.0)).value, 40.0);
        assert_eq!(merge_custom(base, None).value, 40.0);
    }
}
