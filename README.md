# REFLAY

**A personal Bed Wars stats overlay for Hypixel, written in Rust.**
Made by [refrased](https://github.com/Refrased) · IGN: `obfuscating`

REFLAY is a small, dark, always-on-top desktop overlay I built for my own
Hypixel Bed Wars sessions. It reads my local Minecraft log to see who is in
my game, then displays their public Bed Wars statistics from the Hypixel
Public API in a compact, sortable table — the same information I could look
up one player at a time on a stats website, just without alt-tabbing
sixteen times.

> Personal project, currently in development. The source and builds are
> kept private; this page documents the project. REFLAY is not affiliated
> with or endorsed by Hypixel, Mojang, or Microsoft.

## Features

- **Live roster from the game log** — tails Minecraft's `latest.log`;
  `/who` loads the current game, joins/quits update it, and final-killed
  players grey out as the game progresses.
- **Bed Wars stats at a glance** — star with prestige colours, FKDR, WLR,
  BBLR, KDR, final kills, wins, beds broken, winstreak, network level and
  session time, overall or per mode (Solo / Doubles / 3v3v3v3 / 4v4v4v4 /
  4v4), with colour-coded ratios and click-to-sort columns.
- **Threat score** — a transparent heuristic (low star + high FKDR,
  FKDR/WLR mismatch, short session, high winstreak, nicked accounts) shown
  as a percentage with its factor breakdown, so a likely sniper or alt is
  obvious before first rush.
- **Tags** — ME / PARTY / CALL (someone said my name in lobby) / NICKED,
  plus my own local custom tags, and optional support for a custom
  anti-sniper API in the Cubelify format.
- **Session tracker** — snapshots my own stats and diffs them through the
  session: session FKDR/WLR, +finals / +wins / +beds, XP to next star, and
  finals needed to reach the next whole FKDR.
- **Lobby summary** — player count, highest star/FKDR, average FKDR and how
  many players are over my threat threshold.
- **Demo mode** — clearly labelled fixture data for previewing the UI
  without a key or a running game.

## How it works

```
Minecraft latest.log ──► log parser ──► roster ──► Hypixel Public API
                                                      │
                              egui overlay table ◄────┘
```

- Player names come only from my own game log and manual search.
- Names are resolved to UUIDs via Mojang/Microsoft profile lookup, then
  stats are fetched from `GET https://api.hypixel.net/v2/player`.
- Requests are capped at 4 concurrent, cached per player for 5 minutes,
  and back off on rate-limit responses — a full 16-player lobby is 16
  requests, far under the 300 requests / 5 minutes limit.
- Since Hypixel obfuscates names before a game starts, the roster loads
  from `/who` once the game begins, like other overlays.

## API key & privacy

- REFLAY uses my own Hypixel API key, entered once in its Settings and
  stored only in my local app-data folder. **The key is never embedded in
  code or binaries, never shared, and never logged.**
- No data leaves my machine except requests to Mojang/Microsoft (name →
  UUID) and the Hypixel Public API, plus an optional custom anti-sniper
  URL that I configure myself (off by default).
- No automation: REFLAY never sends chat messages, clicks, or inputs into
  the game. It only reads the log file and displays public stats.

## Tech

- Rust + egui/eframe — single native binary, transparent always-on-top
  window, designed to sit over Minecraft in windowed/borderless mode.
- Settings, session snapshot and cache persist locally between launches.

---

*made by refrased*
