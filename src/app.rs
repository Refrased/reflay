//! REFLAY overlay UI (egui). Dark near-black/charcoal + muted deep
//! indigo/plum, glassy compact table, prestige-coloured stars.
//! Credit in UI: "made by refrased".

use eframe::egui;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

use crate::api::{
    fetch_player, now_ms, test_key, AntiSniper, FetchOutcome, FetchResult, RateLimitGate,
};
use crate::config::{format_custom_tags, parse_custom_tags, Config};
use crate::demo::demo_players;
use crate::hotkey::{spawn_hotkeys, OverlayState};
use crate::logparse::{parse_line, LogEvent};
use crate::session::{diff as session_diff, finals_needed, progress, SessionSnapshot};
use crate::stats::{format_duration, prestige, Mode, PlayerStats};
use crate::tail::{autodetect_log_path, candidate_log_paths, LogTailer};
use crate::threat::{merge_custom, threat_score, ThreatInputs, ThreatScore};

const CACHE_TTL: Duration = Duration::from_secs(300);
const LOG_POLL: Duration = Duration::from_millis(250);

// ------------------------------------------------------------ colours

fn rgba(r: u8, g: u8, b: u8, a: u8) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(r, g, b, a)
}

const TEXT: egui::Color32 = egui::Color32::from_rgb(232, 230, 240);
const MUTED: egui::Color32 = egui::Color32::from_rgb(155, 150, 175);
const ACCENT: egui::Color32 = egui::Color32::from_rgb(150, 140, 220);
const DANGER: egui::Color32 = egui::Color32::from_rgb(255, 95, 95);
const WARN: egui::Color32 = egui::Color32::from_rgb(255, 190, 90);
const GOOD: egui::Color32 = egui::Color32::from_rgb(110, 220, 150);

fn ratio_color(v: f64) -> egui::Color32 {
    if v < 1.0 {
        egui::Color32::from_rgb(170, 170, 170)
    } else if v < 3.0 {
        egui::Color32::from_rgb(240, 240, 240)
    } else if v < 5.0 {
        egui::Color32::from_rgb(110, 220, 130)
    } else if v < 10.0 {
        egui::Color32::from_rgb(90, 220, 230)
    } else if v < 25.0 {
        egui::Color32::from_rgb(255, 110, 110)
    } else {
        egui::Color32::from_rgb(255, 190, 60)
    }
}

fn threat_color(v: f32) -> egui::Color32 {
    if v >= 75.0 {
        DANGER
    } else if v >= 50.0 {
        WARN
    } else if v >= 25.0 {
        egui::Color32::from_rgb(240, 230, 160)
    } else {
        MUTED
    }
}

fn minecraft_color(name: &str) -> egui::Color32 {
    match name.to_ascii_lowercase().as_str() {
        "black" => egui::Color32::from_rgb(20, 20, 20),
        "dark_blue" => egui::Color32::from_rgb(40, 40, 200),
        "dark_green" => egui::Color32::from_rgb(0, 170, 0),
        "dark_aqua" => egui::Color32::from_rgb(0, 170, 170),
        "dark_red" => egui::Color32::from_rgb(200, 40, 40),
        "dark_purple" => egui::Color32::from_rgb(170, 0, 170),
        "gold" => egui::Color32::from_rgb(255, 170, 0),
        "gray" | "grey" => egui::Color32::from_rgb(170, 170, 170),
        "dark_gray" | "dark_grey" => egui::Color32::from_rgb(110, 110, 110),
        "blue" => egui::Color32::from_rgb(100, 120, 255),
        "green" => egui::Color32::from_rgb(85, 255, 85),
        "aqua" => egui::Color32::from_rgb(85, 255, 255),
        "red" => egui::Color32::from_rgb(255, 85, 85),
        "light_purple" | "pink" => egui::Color32::from_rgb(255, 110, 220),
        "yellow" => egui::Color32::from_rgb(255, 255, 110),
        "white" => egui::Color32::WHITE,
        other => {
            // Hex like #ff5555 from anti-sniper sources.
            if let Some(hex) = other.strip_prefix('#') {
                if hex.len() == 6 {
                    if let (Ok(r), Ok(g), Ok(b)) = (
                        u8::from_str_radix(&hex[0..2], 16),
                        u8::from_str_radix(&hex[2..4], 16),
                        u8::from_str_radix(&hex[4..6], 16),
                    ) {
                        return egui::Color32::from_rgb(r, g, b);
                    }
                }
            }
            ACCENT
        }
    }
}

fn fmt_num(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn fmt_ratio(v: f64) -> String {
    format!("{v:.2}")
}

// ------------------------------------------------------------ rows

enum RowState {
    Loading,
    Loaded(Box<PlayerStats>),
    Nicked,
    Error(String),
}

struct Row {
    name: String,
    state: RowState,
    me: bool,
    party: bool,
    call: bool,
    final_dead: bool,
    antisniper: Option<AntiSniper>,
}

impl Row {
    fn new(name: &str) -> Row {
        Row {
            name: name.to_string(),
            state: RowState::Loading,
            me: false,
            party: false,
            call: false,
            final_dead: false,
            antisniper: None,
        }
    }
    fn stats(&self) -> Option<&PlayerStats> {
        match &self.state {
            RowState::Loaded(p) => Some(p),
            _ => None,
        }
    }
}

// ------------------------------------------------------------ app

pub struct ReflayApp {
    config: Config,
    rows: Vec<Row>,
    demo_mode: bool,
    show_settings: bool,
    add_input: String,
    tags_text: String,
    status: String,
    tailer: LogTailer,
    last_log_poll: Instant,
    last_autodetect: Instant,
    log_path_display: String,
    party_names: HashSet<String>,
    cache: HashMap<String, (Instant, PlayerStats)>,
    in_flight: HashSet<String>,
    fetch_tx: Sender<FetchResult>,
    fetch_rx: Receiver<FetchResult>,
    gate: RateLimitGate,
    overlay: OverlayState,
    self_stats: Option<PlayerStats>,
    snapshot: Option<SessionSnapshot>,
    last_saved_json: String,
    last_save_attempt: Instant,
    startup_self_fetch_done: bool,
    key_test_tx: Sender<String>,
    key_test_rx: Receiver<String>,
    key_test_status: String,
    key_testing: bool,
}

impl ReflayApp {
    pub fn new(cc: &eframe::CreationContext<'_>, config: Config) -> ReflayApp {
        let ctx = &cc.egui_ctx;
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = rgba(14, 14, 20, 255);
        visuals.window_fill = rgba(18, 17, 26, 255);
        visuals.override_text_color = Some(TEXT);
        visuals.selection.bg_fill = rgba(74, 64, 120, 255);
        visuals.widgets.inactive.bg_fill = rgba(38, 35, 54, 255);
        visuals.widgets.hovered.bg_fill = rgba(54, 48, 80, 255);
        visuals.widgets.active.bg_fill = rgba(74, 64, 120, 255);
        ctx.set_visuals(visuals);
        let mut style = (*ctx.style()).clone();
        style.spacing.item_spacing = egui::vec2(6.0, 4.0);
        style.spacing.button_padding = egui::vec2(7.0, 3.0);
        ctx.set_style(style);

        let overlay = OverlayState::new();
        overlay
            .auto_hide_enabled
            .store(config.hide_when_not_in_minecraft, Ordering::SeqCst);
        spawn_hotkeys(ctx.clone(), overlay.clone());

        let (fetch_tx, fetch_rx) = channel();
        let (key_test_tx, key_test_rx) = channel();
        let tags_text = format_custom_tags(&config.custom_tags);
        let snapshot = SessionSnapshot::load();
        let last_saved_json = serde_json::to_string(&config).unwrap_or_default();

        ReflayApp {
            config,
            rows: Vec::new(),
            demo_mode: false,
            show_settings: false,
            add_input: String::new(),
            tags_text,
            status: "Ready. Type /who in game, add a player manually, or try Demo."
                .to_string(),
            tailer: LogTailer::default(),
            last_log_poll: Instant::now() - LOG_POLL,
            last_autodetect: Instant::now() - Duration::from_secs(10),
            log_path_display: "not found yet".to_string(),
            party_names: HashSet::new(),
            cache: HashMap::new(),
            in_flight: HashSet::new(),
            fetch_tx,
            fetch_rx,
            gate: RateLimitGate::default(),
            overlay,
            self_stats: None,
            snapshot,
            last_saved_json,
            last_save_attempt: Instant::now(),
            startup_self_fetch_done: false,
            key_test_tx,
            key_test_rx,
            key_test_status: String::new(),
            key_testing: false,
        }
    }

    // ------------------------------------------------ fetching

    fn dispatch_fetch(&mut self, ctx: &egui::Context, names: Vec<String>, force: bool) {
        let mut jobs: Vec<String> = Vec::new();
        for name in names {
            let key = name.to_ascii_lowercase();
            if self.in_flight.contains(&key) {
                continue;
            }
            if !force {
                if let Some((at, stats)) = self.cache.get(&key) {
                    if at.elapsed() < CACHE_TTL {
                        let stats = stats.clone();
                        self.apply_loaded(&name, stats);
                        continue;
                    }
                }
            }
            self.in_flight.insert(key);
            jobs.push(name);
        }
        if jobs.is_empty() {
            return;
        }
        let api_key = self.config.api_key.clone();
        let template = self.config.antisniper_url.clone();
        let gate = self.gate.clone();
        let tx = self.fetch_tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            // Cap concurrency at 4: process in chunks of 4 scoped threads.
            for chunk in jobs.chunks(4) {
                std::thread::scope(|scope| {
                    for name in chunk {
                        let tx = tx.clone();
                        let ctx = ctx.clone();
                        let api_key = api_key.clone();
                        let template = template.clone();
                        let gate = gate.clone();
                        scope.spawn(move || {
                            let result = fetch_player(name, &api_key, &template, &gate);
                            let _ = tx.send(result);
                            ctx.request_repaint();
                        });
                    }
                });
            }
        });
    }

    fn apply_loaded(&mut self, requested_name: &str, stats: PlayerStats) {
        let is_self = !self.config.own_ign.is_empty()
            && stats.name.eq_ignore_ascii_case(&self.config.own_ign);
        if is_self && !stats.is_demo {
            self.self_stats = Some(stats.clone());
            if self.snapshot.is_none() {
                let snap = SessionSnapshot::from_player(&stats, now_ms());
                let _ = snap.save();
                self.snapshot = Some(snap);
                self.status = "Session snapshot taken (auto, first self fetch).".to_string();
            }
        }
        if let Some(row) = self
            .rows
            .iter_mut()
            .find(|r| r.name.eq_ignore_ascii_case(requested_name))
        {
            row.name = stats.name.clone();
            row.state = RowState::Loaded(Box::new(stats));
        }
    }

    fn drain_fetch_results(&mut self) {
        while let Ok(result) = self.fetch_rx.try_recv() {
            self.in_flight
                .remove(&result.requested_name.to_ascii_lowercase());
            if let Some(note) = &result.note {
                self.status = note.clone();
            }
            match result.outcome {
                FetchOutcome::Loaded(stats) => {
                    if !stats.is_demo {
                        self.cache.insert(
                            stats.name.to_ascii_lowercase(),
                            (Instant::now(), (*stats).clone()),
                        );
                    }
                    let antisniper = result.antisniper;
                    self.apply_loaded(&result.requested_name, *stats);
                    if let Some(row) = self
                        .rows
                        .iter_mut()
                        .find(|r| r.name.eq_ignore_ascii_case(&result.requested_name))
                    {
                        if antisniper.is_some() {
                            row.antisniper = antisniper;
                        }
                    }
                }
                FetchOutcome::Nicked => {
                    if let Some(row) = self
                        .rows
                        .iter_mut()
                        .find(|r| r.name.eq_ignore_ascii_case(&result.requested_name))
                    {
                        row.state = RowState::Nicked;
                    }
                }
                FetchOutcome::Error(e) => {
                    if let Some(row) = self
                        .rows
                        .iter_mut()
                        .find(|r| r.name.eq_ignore_ascii_case(&result.requested_name))
                    {
                        row.state = RowState::Error(e.clone());
                    }
                    self.status = e;
                }
            }
        }
    }

    // ------------------------------------------------ roster

    fn add_player(&mut self, ctx: &egui::Context, name: &str, call: bool) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        if let Some(row) = self
            .rows
            .iter_mut()
            .find(|r| r.name.eq_ignore_ascii_case(name))
        {
            if call {
                row.call = true;
            }
            return;
        }
        let mut row = Row::new(name);
        row.me = !self.config.own_ign.is_empty()
            && name.eq_ignore_ascii_case(&self.config.own_ign);
        row.party = self.party_names.contains(&name.to_ascii_lowercase());
        row.call = call;
        self.rows.push(row);
        self.dispatch_fetch(ctx, vec![name.to_string()], false);
    }

    fn replace_roster(&mut self, ctx: &egui::Context, names: Vec<String>) {
        // Preserve flags for players who were already tracked.
        let old: HashMap<String, (bool, bool, bool)> = self
            .rows
            .iter()
            .map(|r| {
                (
                    r.name.to_ascii_lowercase(),
                    (r.party, r.call, r.final_dead),
                )
            })
            .collect();
        self.rows.clear();
        for name in &names {
            let mut row = Row::new(name);
            row.me = !self.config.own_ign.is_empty()
                && name.eq_ignore_ascii_case(&self.config.own_ign);
            row.party = self.party_names.contains(&name.to_ascii_lowercase());
            if let Some((party, call, _dead)) = old.get(&name.to_ascii_lowercase()) {
                row.party = row.party || *party;
                row.call = *call;
            }
            self.rows.push(row);
        }
        self.dispatch_fetch(ctx, names, false);
    }

    fn apply_log_event(&mut self, ctx: &egui::Context, event: LogEvent) {
        if self.demo_mode {
            self.status = "Demo mode: log events ignored. Exit Demo for live roster.".into();
            return;
        }
        match event {
            LogEvent::Who(names) => {
                let count = names.len();
                self.replace_roster(ctx, names);
                self.status = format!("/who roster loaded: {count} players.");
            }
            LogEvent::Join(name) => {
                self.status = format!("{name} joined.");
                self.add_player(ctx, &name, false);
            }
            LogEvent::Quit(name) => {
                self.rows.retain(|r| !r.name.eq_ignore_ascii_case(&name));
                self.status = format!("{name} quit.");
            }
            LogEvent::FinalKill { victim, killer } => {
                if self.config.remove_final_dead {
                    self.rows
                        .retain(|r| !r.name.eq_ignore_ascii_case(&victim));
                } else if let Some(row) = self
                    .rows
                    .iter_mut()
                    .find(|r| r.name.eq_ignore_ascii_case(&victim))
                {
                    row.final_dead = true;
                }
                self.status = match killer {
                    Some(k) => format!("FINAL KILL: {victim} by {k}."),
                    None => format!("FINAL KILL: {victim}."),
                };
            }
            LogEvent::BedDestroyed { team, destroyer } => {
                self.status = match destroyer {
                    Some(d) => format!("{team} bed destroyed by {d}!"),
                    None => format!("{team} bed destroyed!"),
                };
            }
            LogEvent::Party(names) => {
                for name in &names {
                    self.party_names.insert(name.to_ascii_lowercase());
                    if let Some(row) = self
                        .rows
                        .iter_mut()
                        .find(|r| r.name.eq_ignore_ascii_case(name))
                    {
                        row.party = true;
                    }
                }
                self.status = format!("Party tagged: {}", names.join(", "));
            }
            LogEvent::Mention { sender } => {
                self.status = format!("{sender} mentioned you — tagged CALL.");
                self.add_player(ctx, &sender, true);
            }
            LogEvent::GameStart => {
                for row in &mut self.rows {
                    row.final_dead = false;
                }
                self.status =
                    "Game started — type /who to load the roster (pregame names are obfuscated)."
                        .into();
            }
            LogEvent::GameJoin => {
                self.status = "Joining game server… type /who after the game starts.".into();
            }
            LogEvent::Lobby => {
                if self.config.clear_on_lobby {
                    self.rows.clear();
                    self.status = "Back in lobby — roster cleared.".into();
                } else {
                    self.status = "Back in lobby.".into();
                }
            }
        }
    }

    fn poll_log(&mut self, ctx: &egui::Context) {
        if self.last_log_poll.elapsed() < LOG_POLL {
            return;
        }
        self.last_log_poll = Instant::now();

        // Resolve which file to tail.
        let custom = self.config.log_path.trim().to_string();
        if !custom.is_empty() {
            let path = PathBuf::from(&custom);
            self.log_path_display = custom.clone();
            self.tailer.set_path(Some(path));
        } else if self.tailer.path.is_none()
            || !self.tailer.is_attached()
            || self.last_autodetect.elapsed() > Duration::from_secs(15)
        {
            self.last_autodetect = Instant::now();
            match autodetect_log_path() {
                Some(path) => {
                    self.log_path_display = path.display().to_string();
                    self.tailer.set_path(Some(path));
                }
                None => {
                    self.log_path_display =
                        "not found — set your latest.log path in Settings".to_string();
                    self.tailer.set_path(None);
                }
            }
        }

        let own_ign = if self.config.mention_detection {
            self.config.own_ign.clone()
        } else {
            String::new()
        };
        for line in self.tailer.poll() {
            if let Some(event) = parse_line(&line, &own_ign) {
                self.apply_log_event(ctx, event);
            }
        }
    }

    // ------------------------------------------------ threat / sorting

    fn row_threat(&self, row: &Row) -> ThreatScore {
        let custom_sniper = self
            .config
            .custom_tag_for(&row.name)
            .map(|t| t.to_ascii_lowercase().contains("sniper"))
            .unwrap_or(false);
        let base = match &row.state {
            RowState::Loaded(p) => threat_score(
                p,
                self.config.mode,
                ThreatInputs {
                    nicked: false,
                    custom_sniper_tag: custom_sniper,
                    now_ms: now_ms(),
                },
            ),
            RowState::Nicked => threat_score(
                &demo_placeholder(),
                self.config.mode,
                ThreatInputs {
                    nicked: true,
                    custom_sniper_tag: custom_sniper,
                    now_ms: now_ms(),
                },
            ),
            _ => ThreatScore {
                value: if custom_sniper { 100.0 } else { 0.0 },
                breakdown: vec![],
            },
        };
        let custom = row.antisniper.as_ref().and_then(|a| a.score);
        merge_custom(base, custom)
    }

    fn sort_value(&self, row: &Row, key: &str) -> f64 {
        let mode = self.config.mode;
        match key {
            "threat" => self.row_threat(row).value as f64,
            "star" => row.stats().map(|p| p.star as f64).unwrap_or(-1.0),
            "index" => row.stats().map(|p| p.index(mode)).unwrap_or(-1.0),
            "fkdr" => row.stats().map(|p| p.mode(mode).fkdr()).unwrap_or(-1.0),
            "finals" => row
                .stats()
                .map(|p| p.mode(mode).final_kills as f64)
                .unwrap_or(-1.0),
            "wlr" => row.stats().map(|p| p.mode(mode).wlr()).unwrap_or(-1.0),
            "wins" => row
                .stats()
                .map(|p| p.mode(mode).wins as f64)
                .unwrap_or(-1.0),
            "bblr" => row.stats().map(|p| p.mode(mode).bblr()).unwrap_or(-1.0),
            "beds" => row
                .stats()
                .map(|p| p.mode(mode).beds_broken as f64)
                .unwrap_or(-1.0),
            "kdr" => row.stats().map(|p| p.mode(mode).kdr()).unwrap_or(-1.0),
            "ws" => row
                .stats()
                .map(|p| p.mode(mode).winstreak as f64)
                .unwrap_or(-1.0),
            "session" => row
                .stats()
                .and_then(|p| p.session_seconds(now_ms()))
                .map(|s| s as f64)
                .unwrap_or(-1.0),
            "netlvl" => row.stats().map(|p| p.network_level).unwrap_or(-1.0),
            _ => 0.0,
        }
    }

    fn sort_rows(&mut self) {
        let key = self.config.sort_column.clone();
        let descending = self.config.sort_descending;
        // Precompute values to keep the borrow checker (and CPU) happy.
        let values: HashMap<String, f64> = self
            .rows
            .iter()
            .map(|r| (r.name.to_ascii_lowercase(), self.sort_value(r, &key)))
            .collect();
        self.rows.sort_by(|a, b| {
            if key == "player" {
                let ord = a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase());
                return if descending { ord.reverse() } else { ord };
            }
            let va = values
                .get(&a.name.to_ascii_lowercase())
                .copied()
                .unwrap_or(0.0);
            let vb = values
                .get(&b.name.to_ascii_lowercase())
                .copied()
                .unwrap_or(0.0);
            let ord = va.partial_cmp(&vb).unwrap_or(std::cmp::Ordering::Equal);
            if descending {
                ord.reverse()
            } else {
                ord
            }
        });
    }

    /// Flip always-on-top live and persist it. On = overlay stays over
    /// Minecraft; off = normal window that other apps can cover.
    fn set_always_on_top(&mut self, ctx: &egui::Context, on: bool) {
        self.config.always_on_top = on;
        ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if on {
            egui::WindowLevel::AlwaysOnTop
        } else {
            egui::WindowLevel::Normal
        }));
        self.status = if on {
            "Always on top ON — overlay stays over Minecraft.".into()
        } else {
            "Always on top OFF — normal window, other apps can cover REFLAY.".into()
        };
    }

    fn save_config_if_changed(&mut self) {
        if self.last_save_attempt.elapsed() < Duration::from_millis(600) {
            return;
        }
        let json = serde_json::to_string(&self.config).unwrap_or_default();
        if json != self.last_saved_json {
            self.last_save_attempt = Instant::now();
            match self.config.save() {
                Ok(()) => self.last_saved_json = json,
                Err(e) => self.status = format!("Config save failed: {e}"),
            }
        }
    }
}

/// Empty stats used only to route nicked rows through threat_score.
fn demo_placeholder() -> PlayerStats {
    PlayerStats {
        name: String::new(),
        uuid: String::new(),
        rank_label: String::new(),
        rank_color: "gray".into(),
        network_level: 0.0,
        star: 0,
        bw_experience: 0,
        coins: 0,
        first_login_ms: None,
        last_login_ms: None,
        last_logout_ms: None,
        modes: Default::default(),
        is_demo: false,
    }
}

// ------------------------------------------------------------ UI pieces

fn pill(ui: &mut egui::Ui, text: &str, fg: egui::Color32, bg: egui::Color32) -> egui::Response {
    egui::Frame::new()
        .fill(bg)
        .corner_radius(egui::CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(5, 1))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).size(10.0).strong().color(fg))
        })
        .response
}

struct ColumnDef {
    key: &'static str,
    label: &'static str,
    width: f32,
}

impl ReflayApp {
    fn visible_columns(&self) -> Vec<ColumnDef> {
        let c = &self.config.columns;
        let mut cols = Vec::new();
        if c.star {
            cols.push(ColumnDef { key: "star", label: "Star", width: 62.0 });
        }
        cols.push(ColumnDef { key: "player", label: "Player", width: 300.0 });
        if c.threat {
            cols.push(ColumnDef { key: "threat", label: "Threat", width: 64.0 });
        }
        if c.index {
            cols.push(ColumnDef { key: "index", label: "Index", width: 76.0 });
        }
        if c.fkdr {
            cols.push(ColumnDef { key: "fkdr", label: "FKDR", width: 62.0 });
        }
        if c.finals {
            cols.push(ColumnDef { key: "finals", label: "Finals", width: 76.0 });
        }
        if c.wlr {
            cols.push(ColumnDef { key: "wlr", label: "WLR", width: 58.0 });
        }
        if c.wins {
            cols.push(ColumnDef { key: "wins", label: "Wins", width: 70.0 });
        }
        if c.bblr {
            cols.push(ColumnDef { key: "bblr", label: "BBLR", width: 58.0 });
        }
        if c.beds {
            cols.push(ColumnDef { key: "beds", label: "Beds", width: 70.0 });
        }
        if c.kdr {
            cols.push(ColumnDef { key: "kdr", label: "KDR", width: 58.0 });
        }
        if c.winstreak {
            cols.push(ColumnDef { key: "ws", label: "WS", width: 48.0 });
        }
        if c.session {
            cols.push(ColumnDef { key: "session", label: "Session", width: 70.0 });
        }
        if c.network_level {
            cols.push(ColumnDef { key: "netlvl", label: "NetLvl", width: 62.0 });
        }
        cols
    }

    fn danger_summary(&self) -> String {
        let mode = self.config.mode;
        let mut max_fkdr = 0.0f64;
        let mut sum_fkdr = 0.0f64;
        let mut loaded = 0usize;
        let mut highest_star = 0u32;
        let mut over_threshold = 0usize;
        for row in &self.rows {
            if row.me {
                continue;
            }
            if self.row_threat(row).value >= self.config.threat_threshold {
                over_threshold += 1;
            }
            if let Some(p) = row.stats() {
                loaded += 1;
                max_fkdr = max_fkdr.max(p.mode(mode).fkdr());
                sum_fkdr += p.mode(mode).fkdr();
                highest_star = highest_star.max(p.star);
            }
        }
        if loaded == 0 {
            return "Lobby danger: —".to_string();
        }
        format!(
            "Lobby danger: max FKDR {:.2} · avg {:.2} · top {}★ · {} over threat {:.0}",
            max_fkdr,
            sum_fkdr / loaded as f64,
            highest_star,
            over_threshold,
            self.config.threat_threshold
        )
    }

    fn top_bar(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let title = ui.label(
                egui::RichText::new("REFLAY")
                    .size(17.0)
                    .strong()
                    .color(ACCENT),
            );
            // Drag the undecorated window by its title.
            let drag = ui.interact(
                title.rect,
                egui::Id::new("reflay-drag"),
                egui::Sense::drag(),
            );
            if drag.dragged() {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            ui.label(
                egui::RichText::new("bedwars overlay · made by refrased")
                    .size(10.0)
                    .color(MUTED),
            );
            if self.demo_mode {
                pill(ui, "DEMO DATA", egui::Color32::BLACK, WARN);
            }
            ui.separator();
            ui.label(
                egui::RichText::new(format!("{} players", self.rows.len()))
                    .size(11.0)
                    .color(TEXT),
            );
            ui.label(
                egui::RichText::new(self.danger_summary())
                    .size(11.0)
                    .color(MUTED),
            );

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("✕").on_hover_text("Close REFLAY").clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                if ui.button("—").on_hover_text("Minimise").clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                }
                #[cfg(windows)]
                if ui
                    .button("Hide")
                    .on_hover_text("Hide overlay (Ctrl+Alt+F10 brings it back)")
                    .clicked()
                {
                    // Manual layer only: auto-hide logic must not
                    // resurrect this when Minecraft refocuses.
                    self.overlay.manual_visible.store(false, Ordering::SeqCst);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                }
                let passthrough = self.overlay.passthrough.load(Ordering::SeqCst);
                let label = if passthrough { "Click-through ON" } else { "Click-through" };
                if ui
                    .button(label)
                    .on_hover_text(
                        "Mouse passes through to Minecraft.\n\
                         Turn off: Ctrl+Alt+F9 (Windows global hotkey),\n\
                         or focus REFLAY and press Esc / F8.",
                    )
                    .clicked()
                {
                    let now = !passthrough;
                    self.overlay.passthrough.store(now, Ordering::SeqCst);
                    ctx.send_viewport_cmd(egui::ViewportCommand::MousePassthrough(now));
                    self.status = if now {
                        "Click-through ON — Ctrl+Alt+F9 (or focus + Esc) to turn off.".into()
                    } else {
                        "Click-through off.".into()
                    };
                }
                if ui
                    .selectable_label(self.show_settings, "Settings")
                    .clicked()
                {
                    self.show_settings = !self.show_settings;
                    if self.show_settings {
                        self.tags_text = format_custom_tags(&self.config.custom_tags);
                    }
                }
                if ui
                    .selectable_label(self.config.always_on_top, "On top")
                    .on_hover_text(
                        "Always on top: overlay stays over Minecraft.\n\
                         Click to turn off (normal window) or back on.\n\
                         Saved in Settings.",
                    )
                    .clicked()
                {
                    let on = !self.config.always_on_top;
                    self.set_always_on_top(ctx, on);
                }
            });
        });

        ui.horizontal(|ui| {
            for mode in Mode::ALL {
                if ui
                    .selectable_label(self.config.mode == mode, mode.label())
                    .clicked()
                {
                    self.config.mode = mode;
                }
            }
            ui.separator();
            let add_resp = ui.add(
                egui::TextEdit::singleline(&mut self.add_input)
                    .hint_text("Add player (comma = several)")
                    .desired_width(190.0),
            );
            let enter = add_resp.lost_focus()
                && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.button("Add").clicked() || enter {
                if self.demo_mode {
                    self.status = "Exit Demo before adding live players.".into();
                } else {
                    let names: Vec<String> = self
                        .add_input
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    for name in names {
                        self.add_player(ctx, &name, false);
                    }
                    self.add_input.clear();
                }
            }
            if ui.button("Refresh").on_hover_text("Re-fetch everyone (bypasses 5-min cache)").clicked() {
                if self.demo_mode {
                    self.status = "Demo data does not refresh.".into();
                } else {
                    let names: Vec<String> =
                        self.rows.iter().map(|r| r.name.clone()).collect();
                    for row in &mut self.rows {
                        if !matches!(row.state, RowState::Loaded(_)) {
                            row.state = RowState::Loading;
                        }
                    }
                    self.dispatch_fetch(ctx, names, true);
                    self.status = "Refreshing roster…".into();
                }
            }
            if ui.button("Clear").clicked() {
                self.rows.clear();
                self.demo_mode = false;
                self.status = "Roster cleared.".into();
            }
            let demo_label = if self.demo_mode { "Exit Demo" } else { "Demo" };
            if ui
                .button(demo_label)
                .on_hover_text("Preview the UI with invented, clearly-labelled demo players")
                .clicked()
            {
                if self.demo_mode {
                    self.rows.clear();
                    self.demo_mode = false;
                    self.status = "Demo off.".into();
                } else {
                    self.rows = demo_players()
                        .into_iter()
                        .map(|p| {
                            let mut row = Row::new(&p.name);
                            row.state = RowState::Loaded(Box::new(p));
                            row
                        })
                        .collect();
                    // One demo party member + one CALL, to preview pills.
                    if let Some(r) = self.rows.get_mut(2) {
                        r.party = true;
                    }
                    if let Some(r) = self.rows.get_mut(5) {
                        r.call = true;
                    }
                    self.demo_mode = true;
                    self.status =
                        "DEMO MODE — invented players, not live data. Nothing here is cached or counted in your session."
                            .into();
                }
            }
            ui.separator();
            ui.label(egui::RichText::new("Opacity").size(11.0).color(MUTED));
            ui.add(egui::Slider::new(&mut self.config.opacity, 0.30..=1.0).show_value(false));
        });

        // Status lines: event toast + log/API state.
        ui.label(
            egui::RichText::new(&self.status)
                .size(11.0)
                .color(egui::Color32::from_rgb(205, 200, 225)),
        );
        let api_state = if self.config.api_key.trim().is_empty() {
            "API key: not set (Settings)".to_string()
        } else if self.gate.seconds_remaining() > 0 {
            format!("API: rate-limited, {}s left", self.gate.seconds_remaining())
        } else {
            "API key: set".to_string()
        };
        let hotkey_state = if self.overlay.hotkeys_active.load(Ordering::SeqCst) {
            " · hotkeys Ctrl+Alt+F9/F10 active"
        } else {
            ""
        };
        ui.label(
            egui::RichText::new(format!(
                "Log: {} · {}{}",
                self.log_path_display, api_state, hotkey_state
            ))
            .size(10.0)
            .color(MUTED),
        );
    }

    fn table(&mut self, ui: &mut egui::Ui) {
        let cols = self.visible_columns();
        let mode = self.config.mode;
        let threshold = self.config.threat_threshold;
        let total_width: f32 = cols.iter().map(|c| c.width).sum::<f32>() + 16.0;

        egui::ScrollArea::both()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_min_width(total_width);
                // Header (click to sort).
                ui.horizontal(|ui| {
                    for col in &cols {
                        let arrow = if self.config.sort_column == col.key {
                            if self.config.sort_descending { " ▼" } else { " ▲" }
                        } else {
                            ""
                        };
                        let btn = ui.add_sized(
                            [col.width, 20.0],
                            egui::Button::new(
                                egui::RichText::new(format!("{}{}", col.label, arrow))
                                    .size(11.0)
                                    .strong()
                                    .color(ACCENT),
                            )
                            .frame(false),
                        );
                        if btn.clicked() {
                            if self.config.sort_column == col.key {
                                self.config.sort_descending = !self.config.sort_descending;
                            } else {
                                self.config.sort_column = col.key.to_string();
                                self.config.sort_descending = col.key != "player";
                            }
                        }
                    }
                });
                ui.separator();

                if self.rows.is_empty() {
                    ui.label(
                        egui::RichText::new(
                            "No players yet. In game: start a Bedwars game, type /who.\n\
                             Or add a player above, or hit Demo to preview.",
                        )
                        .color(MUTED),
                    );
                    return;
                }

                // Snapshot row data for rendering (threat computed once).
                let threats: Vec<ThreatScore> =
                    self.rows.iter().map(|r| self.row_threat(r)).collect();

                for (idx, row) in self.rows.iter().enumerate() {
                    let threat = &threats[idx];
                    let highlighted = threat.value >= threshold && !row.me;
                    let bg = if highlighted {
                        rgba(90, 30, 40, 160)
                    } else if idx % 2 == 0 {
                        rgba(30, 28, 44, 120)
                    } else {
                        rgba(20, 19, 30, 90)
                    };
                    let dim = row.final_dead;
                    let base_color = if dim { MUTED } else { TEXT };

                    egui::Frame::new()
                        .fill(bg)
                        .corner_radius(egui::CornerRadius::same(5))
                        .inner_margin(egui::Margin::symmetric(4, 2))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                for col in &cols {
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(col.width, 20.0),
                                        egui::Layout::left_to_right(egui::Align::Center),
                                        |ui| {
                                            self.cell(ui, row, col.key, mode, threat, base_color);
                                        },
                                    );
                                }
                            });
                            if let RowState::Error(e) = &row.state {
                                ui.label(
                                    egui::RichText::new(format!("⚠ {e}"))
                                        .size(10.0)
                                        .color(DANGER),
                                );
                            }
                        });
                }
            });
    }

    fn cell(
        &self,
        ui: &mut egui::Ui,
        row: &Row,
        key: &str,
        mode: Mode,
        threat: &ThreatScore,
        base_color: egui::Color32,
    ) {
        let stats = row.stats();
        let m = stats.map(|p| p.mode(mode));
        let dash = |ui: &mut egui::Ui| {
            ui.label(egui::RichText::new("—").color(MUTED));
        };
        let num = |ui: &mut egui::Ui, text: String, color: egui::Color32| {
            let mut rt = egui::RichText::new(text).size(12.0).color(color);
            if row.final_dead {
                rt = rt.strikethrough();
            }
            ui.label(rt);
        };

        match key {
            "star" => match stats {
                Some(p) => {
                    let (prestige_name, rgb) = prestige(p.star);
                    let color = egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                    let resp = ui.label(
                        egui::RichText::new(format!("[{}✫]", p.star))
                            .size(12.0)
                            .strong()
                            .color(if row.final_dead { MUTED } else { color }),
                    );
                    resp.on_hover_text(format!(
                        "{} prestige{}",
                        prestige_name,
                        if p.star >= 1000 {
                            " (multi-colour in game; single accent here)"
                        } else {
                            ""
                        }
                    ));
                }
                None => dash(ui),
            },
            "player" => {
                if matches!(row.state, RowState::Loading) {
                    ui.add(egui::Spinner::new().size(12.0));
                }
                if let Some(p) = stats {
                    if !p.rank_label.is_empty() {
                        ui.label(
                            egui::RichText::new(format!("[{}]", p.rank_label))
                                .size(11.0)
                                .strong()
                                .color(minecraft_color(&p.rank_color)),
                        );
                    }
                }
                let mut name_rt = egui::RichText::new(&row.name)
                    .size(12.5)
                    .strong()
                    .color(base_color);
                if row.final_dead {
                    name_rt = name_rt.strikethrough();
                }
                ui.label(name_rt);
                if row.me {
                    pill(ui, "ME", egui::Color32::WHITE, rgba(74, 64, 140, 255));
                }
                if row.party {
                    pill(ui, "PARTY", egui::Color32::WHITE, rgba(30, 90, 90, 255));
                }
                if row.call {
                    pill(ui, "CALL", egui::Color32::BLACK, WARN);
                }
                if matches!(row.state, RowState::Nicked) {
                    pill(ui, "NICKED?", egui::Color32::WHITE, rgba(150, 40, 50, 255));
                }
                if row.final_dead {
                    pill(ui, "FINAL", egui::Color32::WHITE, rgba(80, 80, 90, 255));
                }
                if let Some(tag) = self.config.custom_tag_for(&row.name) {
                    let is_sniper = tag.to_ascii_lowercase().contains("sniper");
                    let bg = if is_sniper {
                        rgba(170, 30, 40, 255)
                    } else {
                        rgba(80, 60, 130, 255)
                    };
                    pill(ui, tag, egui::Color32::WHITE, bg);
                }
                if let Some(anti) = &row.antisniper {
                    for tag in &anti.tags {
                        let resp = pill(
                            ui,
                            &tag.text,
                            egui::Color32::WHITE,
                            rgba(60, 50, 90, 255),
                        );
                        if !tag.tooltip.is_empty() {
                            resp.on_hover_text(&tag.tooltip);
                        }
                        let _ = minecraft_color(&tag.color);
                    }
                }
                if stats.map(|p| p.is_demo).unwrap_or(false) {
                    pill(ui, "DEMO", egui::Color32::BLACK, WARN);
                }
            }
            "threat" => {
                if matches!(row.state, RowState::Loading) {
                    ui.label(egui::RichText::new("…").color(MUTED));
                } else {
                    let resp = ui.label(
                        egui::RichText::new(format!("{:.0}%", threat.value))
                            .size(12.0)
                            .strong()
                            .color(threat_color(threat.value)),
                    );
                    resp.on_hover_text(threat.tooltip());
                }
            }
            "index" => match stats {
                Some(p) => num(ui, format!("{:.0}", p.index(mode)), base_color),
                None => dash(ui),
            },
            "fkdr" => match m {
                Some(m) => num(ui, fmt_ratio(m.fkdr()), ratio_color(m.fkdr())),
                None => dash(ui),
            },
            "finals" => match m {
                Some(m) => num(ui, fmt_num(m.final_kills), base_color),
                None => dash(ui),
            },
            "wlr" => match m {
                Some(m) => num(ui, fmt_ratio(m.wlr()), ratio_color(m.wlr())),
                None => dash(ui),
            },
            "wins" => match m {
                Some(m) => num(ui, fmt_num(m.wins), base_color),
                None => dash(ui),
            },
            "bblr" => match m {
                Some(m) => num(ui, fmt_ratio(m.bblr()), ratio_color(m.bblr())),
                None => dash(ui),
            },
            "beds" => match m {
                Some(m) => num(ui, fmt_num(m.beds_broken), base_color),
                None => dash(ui),
            },
            "kdr" => match m {
                Some(m) => num(ui, fmt_ratio(m.kdr()), ratio_color(m.kdr())),
                None => dash(ui),
            },
            "ws" => match m {
                Some(m) => {
                    let color = if m.winstreak >= 10 {
                        DANGER
                    } else if m.winstreak >= 5 {
                        WARN
                    } else {
                        base_color
                    };
                    num(ui, m.winstreak.to_string(), color)
                }
                None => dash(ui),
            },
            "session" => match stats.and_then(|p| p.session_seconds(now_ms())) {
                Some(secs) => {
                    let color = if secs < 15 * 60 { WARN } else { base_color };
                    let resp = ui.label(
                        egui::RichText::new(format_duration(secs))
                            .size(12.0)
                            .color(color),
                    );
                    resp.on_hover_text(
                        "Time since this player logged in (short = possible fresh queue/sniper signal).",
                    );
                }
                None => dash(ui),
            },
            "netlvl" => match stats {
                Some(p) => num(ui, format!("{:.0}", p.network_level), base_color),
                None => dash(ui),
            },
            _ => dash(ui),
        }
    }

    fn session_panel(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Session")
                    .strong()
                    .color(ACCENT),
            );
            if self.config.own_ign.is_empty() {
                ui.label(
                    egui::RichText::new("Set your IGN in Settings to track your session.")
                        .color(MUTED)
                        .size(11.0),
                );
            } else if let (Some(snap), Some(current)) = (&self.snapshot, &self.self_stats) {
                let d = session_diff(snap, current);
                let (into, needed, frac) = progress(current);
                ui.label(
                    egui::RichText::new(format!(
                        "{} · {}W/{}L (WLR {:.2}) · +{} finals / {} fd (FKDR {:.2}) · +{} kills / {} deaths (KDR {:.2}) · +{} beds (BBLR {:.2}) · {} games · +{} XP · +{}★",
                        current.name,
                        d.wins.max(0),
                        d.losses.max(0),
                        d.session_wlr(),
                        d.final_kills.max(0),
                        d.final_deaths.max(0),
                        d.session_fkdr(),
                        d.kills.max(0),
                        d.deaths.max(0),
                        d.session_kdr(),
                        d.beds_broken.max(0),
                        d.session_bblr(),
                        d.games.max(0),
                        fmt_num(d.xp_gained.max(0) as u64),
                        d.stars_gained.max(0),
                    ))
                    .size(11.5)
                    .color(TEXT),
                );
                ui.add(
                    egui::ProgressBar::new(frac)
                        .desired_width(130.0)
                        .text(format!("{}★ {}/{} XP", current.star, fmt_num(into), fmt_num(needed))),
                );
                if let Some(needed_finals) = finals_needed(current) {
                    ui.label(
                        egui::RichText::new(format!(
                            "{needed_finals} finals to next whole FKDR"
                        ))
                        .size(11.0)
                        .color(MUTED),
                    );
                }
            } else if self.snapshot.is_some() {
                ui.label(
                    egui::RichText::new(
                        "Snapshot saved — hit Refresh self to see session diff.",
                    )
                    .color(MUTED)
                    .size(11.0),
                );
            } else {
                ui.label(
                    egui::RichText::new(
                        "No snapshot yet — Refresh self takes one automatically.",
                    )
                    .color(MUTED)
                    .size(11.0),
                );
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Reset session").clicked() {
                    self.snapshot = None;
                    SessionSnapshot::delete_saved();
                    self.status = "Session reset. Refresh self for a fresh snapshot.".into();
                }
                if ui.button("Snapshot now").clicked() {
                    match &self.self_stats {
                        Some(current) if !current.is_demo => {
                            let snap = SessionSnapshot::from_player(current, now_ms());
                            let _ = snap.save();
                            self.snapshot = Some(snap);
                            self.status = "Session snapshot taken.".into();
                        }
                        _ => {
                            self.status =
                                "No self stats yet — Refresh self first (demo never counts)."
                                    .into();
                        }
                    }
                }
                if ui.button("Refresh self").clicked() {
                    if self.config.own_ign.trim().is_empty() {
                        self.status = "Set your IGN in Settings first.".into();
                    } else if self.demo_mode {
                        self.status = "Exit Demo to fetch your real stats.".into();
                    } else {
                        let ign = self.config.own_ign.trim().to_string();
                        self.dispatch_fetch(ctx, vec![ign], true);
                        self.status = "Fetching your stats…".into();
                    }
                }
            });
        });
        if let Some(snap) = &self.snapshot {
            let age_secs = (now_ms() - snap.taken_at_ms) / 1000;
            ui.label(
                egui::RichText::new(format!(
                    "Snapshot: {} · taken {} ago · persists across restarts until reset",
                    snap.ign,
                    format_duration(age_secs)
                ))
                .size(10.0)
                .color(MUTED),
            );
        }
    }

    fn settings_panel(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.heading(egui::RichText::new("Settings").color(ACCENT));
            ui.label(
                egui::RichText::new(
                    "Saved locally only (%LOCALAPPDATA%\\REFLAY\\config.json on Windows). \
                     The API key is never logged or sent anywhere except api.hypixel.net.",
                )
                .size(10.5)
                .color(MUTED),
            );
            ui.separator();

            ui.label(egui::RichText::new("Hypixel API key").strong());
            ui.add(
                egui::TextEdit::singleline(&mut self.config.api_key)
                    .password(true)
                    .hint_text("Paste key (hidden)")
                    .desired_width(f32::INFINITY),
            );
            ui.label(
                egui::RichText::new(
                    "Get a dev key at developer.hypixel.net — dev keys expire in days; \
                     apply for a personal/production key there for a permanent one.",
                )
                .size(10.5)
                .color(MUTED),
            );
            ui.hyperlink_to(
                "developer.hypixel.net",
                "https://developer.hypixel.net",
            );
            ui.horizontal(|ui| {
                let test_label = if self.key_testing { "Testing…" } else { "Test Key" };
                if ui.button(test_label).clicked() && !self.key_testing {
                    self.key_testing = true;
                    self.key_test_status = "Testing key against api.hypixel.net…".into();
                    let key = self.config.api_key.clone();
                    let ign = self.config.own_ign.clone();
                    let tx = self.key_test_tx.clone();
                    let ctx2 = ctx.clone();
                    std::thread::spawn(move || {
                        let result = test_key(&key, &ign);
                        let _ = tx.send(result);
                        ctx2.request_repaint();
                    });
                }
                if ui.button("Clear Key").clicked() {
                    self.config.api_key.clear();
                    self.key_test_status = "Key cleared from this PC.".into();
                    self.status = "API key cleared. Paste a new one in Settings to go live.".into();
                }
                if !self.config.api_key.trim().is_empty() {
                    ui.label(
                        egui::RichText::new("Key saved locally (masked, paste-once).")
                            .size(10.5)
                            .color(GOOD),
                    );
                }
            });
            if !self.key_test_status.is_empty() {
                ui.label(
                    egui::RichText::new(&self.key_test_status)
                        .size(11.0)
                        .color(TEXT),
                );
            }

            ui.separator();
            ui.label(egui::RichText::new("Your IGN").strong());
            ui.add(
                egui::TextEdit::singleline(&mut self.config.own_ign)
                    .hint_text("Your Minecraft IGN")
                    .desired_width(f32::INFINITY),
            );
            if ui.button("Fetch my stats / session").clicked()
                && !self.config.own_ign.trim().is_empty()
                && !self.demo_mode
            {
                let ign = self.config.own_ign.trim().to_string();
                self.dispatch_fetch(ctx, vec![ign], true);
            }

            ui.separator();
            ui.label(egui::RichText::new("Minecraft log (latest.log)").strong());
            ui.label(
                egui::RichText::new(format!("Tailing: {}", self.log_path_display))
                    .size(10.5)
                    .color(MUTED),
            );
            ui.add(
                egui::TextEdit::singleline(&mut self.config.log_path)
                    .hint_text("Custom path (empty = auto-detect)")
                    .desired_width(f32::INFINITY),
            );
            if ui.button("Auto-detect log").clicked() {
                self.config.log_path.clear();
                self.tailer.set_path(None);
                self.last_autodetect = Instant::now() - Duration::from_secs(60);
                self.status = "Auto-detecting latest.log…".into();
            }
            ui.collapsing("Candidate paths checked", |ui| {
                for path in candidate_log_paths() {
                    let exists = path.is_file();
                    ui.label(
                        egui::RichText::new(format!(
                            "{} {}",
                            if exists { "✓" } else { "·" },
                            path.display()
                        ))
                        .size(9.5)
                        .color(if exists { GOOD } else { MUTED }),
                    );
                }
                ui.label(
                    egui::RichText::new(
                        "Candidates, not guarantees — client layouts change. \
                         If yours is elsewhere, paste the full path above.",
                    )
                    .size(9.5)
                    .color(MUTED),
                );
            });

            ui.separator();
            ui.label(egui::RichText::new("Overlay").strong());
            ui.horizontal(|ui| {
                ui.label("Opacity");
                ui.add(egui::Slider::new(&mut self.config.opacity, 0.30..=1.0));
            });
            ui.horizontal(|ui| {
                ui.label("Threat highlight ≥");
                ui.add(egui::Slider::new(
                    &mut self.config.threat_threshold,
                    0.0..=100.0,
                ));
            });
            ui.checkbox(&mut self.config.remove_final_dead, "Remove final-dead players");
            ui.checkbox(&mut self.config.clear_on_lobby, "Clear roster back in lobby");
            ui.checkbox(
                &mut self.config.mention_detection,
                "Tag players who say your IGN (CALL)",
            );
            ui.checkbox(&mut self.config.show_session_panel, "Show session panel");
            let mut always_on_top = self.config.always_on_top;
            if ui
                .checkbox(
                    &mut always_on_top,
                    "Always on top (stay over Minecraft)",
                )
                .changed()
            {
                self.set_always_on_top(ctx, always_on_top);
            }
            let mut hide_away = self.config.hide_when_not_in_minecraft;
            if ui
                .checkbox(
                    &mut hide_away,
                    "Hide when alt-tabbed away from Minecraft",
                )
                .on_hover_text(
                    "REFLAY hides itself when another app is in front and \
                     comes back when Minecraft (or REFLAY) is focused. \
                     Manual hide (Ctrl+Alt+F10) is separate and is never \
                     overridden by this. Windows only.",
                )
                .changed()
            {
                self.config.hide_when_not_in_minecraft = hide_away;
                self.overlay
                    .auto_hide_enabled
                    .store(hide_away, Ordering::SeqCst);
                if !hide_away {
                    // Turning it off un-hides immediately (manual
                    // layer still respected).
                    self.overlay.auto_hidden.store(false, Ordering::SeqCst);
                    self.overlay.auto_suppressed.store(false, Ordering::SeqCst);
                    self.overlay.apply_visibility(ctx);
                }
                self.status = if hide_away {
                    "Auto-hide ON — REFLAY hides when you alt-tab away from Minecraft."
                        .into()
                } else {
                    "Auto-hide OFF — REFLAY stays visible when you alt-tab.".into()
                };
            }
            ui.label(
                egui::RichText::new(
                    "Play Minecraft windowed/borderless — exclusive fullscreen covers overlays. \
                     Click-through: button up top, Ctrl+Alt+F9 to toggle (Windows), \
                     Ctrl+Alt+F10 hide/show.",
                )
                .size(10.5)
                .color(MUTED),
            );

            ui.separator();
            ui.label(egui::RichText::new("Columns").strong());
            let c = &mut self.config.columns;
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut c.star, "Star");
                ui.checkbox(&mut c.threat, "Threat");
                ui.checkbox(&mut c.index, "Index");
                ui.checkbox(&mut c.fkdr, "FKDR");
                ui.checkbox(&mut c.finals, "Finals");
                ui.checkbox(&mut c.wlr, "WLR");
                ui.checkbox(&mut c.wins, "Wins");
                ui.checkbox(&mut c.bblr, "BBLR");
                ui.checkbox(&mut c.beds, "Beds");
                ui.checkbox(&mut c.kdr, "KDR");
                ui.checkbox(&mut c.winstreak, "WS");
                ui.checkbox(&mut c.session, "Session");
                ui.checkbox(&mut c.network_level, "NetLvl");
            });

            ui.separator();
            ui.label(egui::RichText::new("Custom tags (one per line: name=TAG)").strong());
            ui.add(
                egui::TextEdit::multiline(&mut self.tags_text)
                    .hint_text("someplayer=SNIPER\nfriendname=FRIEND")
                    .desired_rows(4)
                    .desired_width(f32::INFINITY),
            );
            if ui.button("Apply tags").clicked() {
                self.config.custom_tags = parse_custom_tags(&self.tags_text);
                self.status = format!(
                    "{} custom tag(s) saved. A SNIPER tag pins threat to 100%.",
                    self.config.custom_tags.len()
                );
            }

            ui.separator();
            ui.label(egui::RichText::new("Custom anti-sniper URL (optional)").strong());
            ui.add(
                egui::TextEdit::singleline(&mut self.config.antisniper_url)
                    .hint_text("https://…?id={{id}}&name={{name}}&sources={{sources}}")
                    .desired_width(f32::INFINITY),
            );
            ui.label(
                egui::RichText::new(
                    "Off by default, nothing prefilled. If you paste a Cubelify-format \
                     endpoint, REFLAY GETs it per player: {{id}} = dashed UUID, \
                     {{name}} = IGN, {{sources}} = reflay. Response \
                     {score:{value},tags:[{text,tooltip,color}]} is merged: displayed \
                     threat = max(REFLAY heuristic, source score); tags show as pills.",
                )
                .size(10.5)
                .color(MUTED),
            );

            ui.separator();
            ui.label(
                egui::RichText::new(
                    "REFLAY · personal overlay · made by refrased\n\
                     Threat score is REFLAY's own heuristic over public stats — \
                     hover a % for the breakdown. It is not a sniper database.",
                )
                .size(10.5)
                .color(MUTED),
            );
        });
    }
}

impl eframe::App for ReflayApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.05, 0.05, 0.08, self.config.opacity.clamp(0.05, 1.0)]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Keep polling the log + repainting even without input.
        ctx.request_repaint_after(LOG_POLL);
        // Keep the poll/hotkey threads' view of the auto-hide
        // setting in sync with config.
        self.overlay.auto_hide_enabled.store(
            self.config.hide_when_not_in_minecraft,
            Ordering::SeqCst,
        );

        // Esc / F8 while focused turns click-through off (recovery path
        // when global hotkeys are unavailable).
        if self.overlay.passthrough.load(Ordering::SeqCst)
            && ctx.input(|i| {
                i.key_pressed(egui::Key::Escape) || i.key_pressed(egui::Key::F8)
            })
        {
            self.overlay.passthrough.store(false, Ordering::SeqCst);
            ctx.send_viewport_cmd(egui::ViewportCommand::MousePassthrough(false));
            self.status = "Click-through off.".into();
        }

        if !self.startup_self_fetch_done {
            self.startup_self_fetch_done = true;
            if !self.config.own_ign.trim().is_empty()
                && !self.config.api_key.trim().is_empty()
            {
                let ign = self.config.own_ign.trim().to_string();
                self.dispatch_fetch(ctx, vec![ign], false);
            }
            if self.config.api_key.trim().is_empty() {
                self.show_settings = true;
                self.status =
                    "First run: paste your Hypixel API key + IGN in Settings, then Demo to preview."
                        .into();
            }
        }

        while let Ok(result) = self.key_test_rx.try_recv() {
            self.key_testing = false;
            self.key_test_status = result.clone();
            self.status = result;
        }
        self.drain_fetch_results();
        self.poll_log(ctx);
        self.sort_rows();

        let alpha = (self.config.opacity.clamp(0.05, 1.0) * 255.0) as u8;
        let panel_frame = egui::Frame::new()
            .fill(rgba(14, 14, 20, alpha))
            .inner_margin(egui::Margin::symmetric(10, 8));

        egui::TopBottomPanel::top("reflay-top")
            .frame(panel_frame)
            .show(ctx, |ui| self.top_bar(ctx, ui));

        if self.config.show_session_panel {
            egui::TopBottomPanel::bottom("reflay-session")
                .frame(panel_frame)
                .show(ctx, |ui| self.session_panel(ctx, ui));
        }

        if self.show_settings {
            egui::SidePanel::right("reflay-settings")
                .frame(panel_frame)
                .default_width(320.0)
                .min_width(260.0)
                .show(ctx, |ui| self.settings_panel(ctx, ui));
        }

        egui::CentralPanel::default()
            .frame(panel_frame)
            .show(ctx, |ui| {
                self.table(ui);
                // Manual resize handle (undecorated windows don't always
                // get edge-resize on Windows).
                let rect = ui.max_rect();
                let handle = egui::Rect::from_min_size(
                    egui::pos2(rect.right() - 18.0, rect.bottom() - 18.0),
                    egui::vec2(18.0, 18.0),
                );
                let resp = ui.interact(
                    handle,
                    egui::Id::new("reflay-resize"),
                    egui::Sense::drag(),
                );
                ui.painter().text(
                    handle.center(),
                    egui::Align2::CENTER_CENTER,
                    "◢",
                    egui::FontId::proportional(12.0),
                    MUTED,
                );
                if resp.dragged() {
                    let size = ctx.screen_rect().size() + resp.drag_delta();
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(
                        size.max(egui::vec2(560.0, 300.0)),
                    ));
                }
            });

        // Persist window size (debounced by save_config_if_changed).
        let size = ctx.screen_rect().size();
        if (size.x - self.config.window_width).abs() > 2.0
            || (size.y - self.config.window_height).abs() > 2.0
        {
            self.config.window_width = size.x;
            self.config.window_height = size.y;
        }
        self.save_config_if_changed();
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let _ = self.config.save();
    }
}
