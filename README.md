<p align="center">
  <img src="assets/banner.svg" alt="REFLAY — Hypixel Bedwars overlay in Rust" width="100%">
</p>

<p align="center">
  <a href="https://github.com/Refrased/reflay/actions/workflows/ci.yml"><img src="https://github.com/Refrased/reflay/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-ff4655" alt="MIT license"></a>
  <a href="https://github.com/Refrased/reflay/releases"><img src="https://img.shields.io/github/v/release/Refrased/reflay?color=ff4655" alt="Latest release"></a>
  <img src="https://img.shields.io/badge/platform-Windows-2b2b3a" alt="Windows">
  <img src="https://img.shields.io/badge/Rust-egui-2b2b3a" alt="Rust + egui">
</p>

# REFLAY — know who you're queueing into

A dark, glassy **Hypixel Bedwars stats overlay** in Rust (egui). It
tails your Minecraft `latest.log`, loads the roster from `/who`,
fetches public Hypixel stats, and shows star/prestige, a transparent
**threat score**, Index, FKDR, finals, WLR, wins, BBLR, winstreak and
session time — sortable, per mode (Overall / Solo / Doubles / 3s / 4s
/ 4v4) — plus your own session stats, all in a transparent
always-on-top window that gets out of the way when you alt-tab.

Open source (MIT) · **made by refrased** · [refrased.dev](https://refrased.dev)

> ⭐ If REFLAY saves you from one sniper queue, a star helps other
> Bedwars players find it.

<p align="center">
  <img src="assets/demo-preview.svg" alt="Illustrative render of REFLAY demo mode with invented demo players" width="100%">
</p>

<sub>Illustrative render of the built-in demo fixtures — run REFLAY and
hit **Demo** to preview the real UI with invented, clearly labelled
demo players. No key or log needed; demo data never mixes into the
live roster, cache or your session.</sub>

## Why REFLAY

- **Transparent threat score.** Not a black-box sniper database: hover
  any % for the exact factor breakdown, tune the highlight threshold,
  pin your own `SNIPER`/`FRIEND` tags. [How it works ↓](#threat-score-read-this-before-trusting-it)
- **Your key, your PC.** No API key is embedded in the source or any
  build. You paste your own Hypixel key once; it lives only in
  `%LOCALAPPDATA%\REFLAY\config.json`, masked in the UI, never logged,
  sent only as a header to `api.hypixel.net`.
- **No telemetry, no accounts.** REFLAY talks to Mojang profile lookup,
  `api.hypixel.net`, and an optional anti-sniper URL *only if you set
  one*. Nothing else.
- **Built to disappear.** Click-through mode, global hotkeys,
  alt-tab auto-hide, opacity slider, always-on-top toggle.
- **Session tracking.** Snapshot diffing: session W/L, FKDR, BBLR,
  beds, XP/stars gained, finals needed for the next whole FKDR.
- **38 unit tests** over the log parser, ratios, prestige/XP curve,
  threat scoring, session diff, config round-trip + key redaction.

Inspired by the feature ideas of Cubelify, Abyss and stat trackers; no
code, assets or branding copied from any of them.

## Install

### Option A — release exe (Windows)

Grab `reflay-windows.zip` from
[Releases](https://github.com/Refrased/reflay/releases), unzip, run
`reflay.exe`. The exe is unsigned, so SmartScreen may warn on first
run (**More info → Run anyway**) — or build it yourself below and
skip the warning entirely.

### Option B — build from source (Windows)

You need Rust ([rustup](https://rustup.rs), MSVC toolchain) + VS C++
Build Tools.

```bat
git clone https://github.com/Refrased/reflay
cd reflay
build.bat
target\release\reflay.exe
```

`build.bat` runs `cargo build --release`. First build downloads crates
and takes a few minutes; later builds are fast — don't delete
`target\` between updates unless you want a full rebuild.

## First-run setup

REFLAY opens Settings automatically when no API key is saved.

1. **API key** — get a development key at
   [developer.hypixel.net](https://developer.hypixel.net), paste it
   into Settings → Hypixel API key, hit **Test Key** (it fetches your
   own player stats with the key and shows the exact HTTP result +
   rate-limit remaining — API v2 has no key-info endpoint, so this is
   a real end-to-end check; it needs your IGN set below).
   - Dev keys **expire after a few days** — if Test Key says HTTP 403,
     regenerate. For a permanent key, apply for a personal/production
     key on the same dashboard.
   - **Clear Key** removes it from this PC. Never paste your key into
     chats, code or screenshots — if you have, regenerate it.
2. **Your IGN** — prefilled as `obfuscating` (editable in Settings;
   used for the ME tag, CALL detection and session stats), then
   **Fetch my stats / session**.
3. **Log path** — auto-detected from candidate locations (vanilla /
   Forge / Fabric `.minecraft\logs`, Lunar
   `.lunarclient\offline\multiver\logs`, Badlion and Feather
   candidates). The status line always shows exactly which file is
   being tailed. These are *candidates*, not guarantees — client
   layouts change between versions. If it says "not found", open
   Settings → Minecraft log, expand "Candidate paths checked", and
   paste your real `latest.log` full path into the custom-path field.
4. **Demo** button previews the whole UI with invented demo players —
   no key or log needed.

## Playing with it

- Play Minecraft in **windowed or borderless** mode. Exclusive
  fullscreen covers every overlay, REFLAY included.
- **Pregame names are obfuscated by Hypixel**, so no overlay can list
  the lobby before the game starts. When the game starts, type
  **`/who`** — REFLAY reads the `ONLINE:` response from your log and
  loads everyone. Joins/quits after that update the roster live.
- Also parsed from the log: final kills (row greys out, or auto-remove
  if enabled), bed destructions (status line), `/party list` (PARTY
  tags), and players who say your IGN in chat (CALL tag, toggleable).
  Returning to a lobby can clear the roster (toggleable).
- Drag the window by the **REFLAY** title. Resize from the ◢ corner.
  Opacity slider is in the top bar and Settings.
- Click any column header to sort; click again to flip direction.
  Columns toggle in Settings. Manual add box accepts several names
  separated by commas. Refresh re-fetches everyone (5-minute
  per-player cache, max 4 concurrent, rate-limit backoff shown in the
  status line).

### Hotkeys & window behaviour (Windows)

| Keys | Action |
| --- | --- |
| `Ctrl+Alt+F9` | Toggle click-through (mouse passes to Minecraft) |
| `Ctrl+Alt+F10` | Hide / show the overlay |
| `Esc` or `F8` (REFLAY focused) | Turn click-through off |

- **Always-on-top** is on by default; toggle it in the header (**On
  top**) or Settings for a normal window.
- **Alt-tab auto-hide** (on by default, Settings checkbox to turn
  off): REFLAY hides ~half a second after you alt-tab away from
  Minecraft and returns when Minecraft — or REFLAY itself, e.g.
  clicking Settings — is in front again. Detection is the foreground
  window's title (Minecraft / Lunar Client / Badlion / Feather) or
  process (`javaw.exe`/`java.exe`), polled every 250 ms with a 2-poll
  debounce. Manual hide is separate: if you hid REFLAY with
  Ctrl+Alt+F10 or the Hide button, alt-tabbing back will *not*
  resurrect it. Click-through state survives hide/show.

## Threat score (read this before trusting it)

The Threat % is **REFLAY's own transparent heuristic over public
stats — not Cubelify data and not a sniper database.** Hover any % for
the exact breakdown. Factors: high FKDR; low star + high FKDR
(alt-shaped account); FKDR far above WLR; very short session (just
logged in); high winstreak; many finals in few games; high-star
veteran danger; no Mojang/Hypixel record (NICKED? = 65%); your own
custom `SNIPER` tag pins it to 100%. Rows at/above your threshold
(Settings, default 60%) are highlighted.

Limits: it cannot know intent. A legit alt, a returning player on a
fresh account, or a cracked low-star will score high; a sniper on an
old main with normal stats will score low. Treat it as "look at this
row first", not proof.

## Session stats

First self-fetch auto-takes a snapshot (persisted in
`%LOCALAPPDATA%\REFLAY\session.json`, survives restarts). **Refresh
self** diffs against it: W/L + session WLR, finals/final-deaths +
session FKDR, beds + BBLR, games, XP and stars gained, star-progress
bar (500/1000/2000/3500 XP for the first four stars of a prestige,
then 5000/star), and finals needed to reach the next whole FKDR.
**Snapshot now** re-baselines; **Reset session** clears it.

## Custom tags & custom anti-sniper (optional)

- Settings → Custom tags, one per line: `name=SNIPER`, `name=FRIEND`.
  Tags show as pills; a SNIPER tag pins threat to 100%.
- Settings → Custom anti-sniper URL: **off by default, nothing
  prefilled.** If you have a Cubelify-format endpoint, paste its URL
  template with `{{id}}` (dashed UUID), `{{name}}` and `{{sources}}`
  placeholders. REFLAY GETs it per player on add/refresh and merges
  `{score:{value}, tags:[{text,tooltip,color}]}`: displayed threat =
  **max(REFLAY heuristic, source score)** (a source can raise, never
  lower, the score), tags render as pills. Failures only add a status
  note — they never break a row. Only paste endpoints you trust; the
  request reveals which players you're looking up to that server.

## Privacy

REFLAY talks to exactly: Mojang/Microsoft profile lookup (IGN→UUID,
with playerdb.co as fallback), `api.hypixel.net` (stats, your key in
the header), and the custom anti-sniper URL **only if you set one**.
No telemetry, no accounts, nothing uploaded. Config, session snapshot
and crash log live in `%LOCALAPPDATA%\REFLAY\` (crash.log also lands
next to the exe). The API key is never written to any log.

## Rules note

Plainly: stat overlays live in a grey area of Hypixel's rules and
people have argued both ways for years. REFLAY only reads your own log
file and public API stats — it does not modify the game, inject, or
automate anything — but use it at your own risk and your own judgement.

## FAQ / troubleshooting

- **Roster never loads** — check the status line's log path is the
  client you're actually playing on, and that you typed `/who` after
  the game started (pregame names are obfuscated).
- **HTTP 403** — key expired/invalid/not yet approved; regenerate
  (dev keys die in days; a personal key works only once its
  application review is approved) and Test Key again.
- **HTTP 429** — rate limited; REFLAY backs off automatically and
  says for how long. Refreshing constantly makes it worse.
- **Everyone shows NICKED?** — usually a wrong log file (another
  client's old log) or names that aren't real accounts.
- **Overlay invisible in game** — exclusive fullscreen; switch to
  borderless/windowed. Or Ctrl+Alt+F10 if you hid it.
- **Hotkeys do nothing** — another app may own Ctrl+Alt+F9/F10. Focus
  REFLAY (Alt+Tab) and use Esc/F8 or the buttons.
- **SmartScreen warns about the exe** — it's unsigned. Build from
  source if you'd rather not trust a binary; that's why it's open.
- **Crash** — send `crash.log` (next to the exe and in
  `%LOCALAPPDATA%\REFLAY\`) with a [bug report](https://github.com/Refrased/reflay/issues/new?template=bug_report.md).
  Check it contains no API key first (it shouldn't).

## Roadmap

- [ ] Signed release exe (no SmartScreen warning)
- [ ] Demo GIF from real gameplay in this README
- [ ] More client log-path candidates with verified layouts
- [ ] Per-mode threat thresholds
- [ ] Configurable hotkeys

Want one of these, or something else?
[Open an issue](https://github.com/Refrased/reflay/issues/new?template=feature_request.md)
— and see [CONTRIBUTING.md](CONTRIBUTING.md) if you want to build it.

## Layout

```
src/main.rs      entry, transparent always-on-top window, crash handler
src/app.rs       egui UI: table, settings, session panel, roster logic
src/logparse.rs  latest.log chat parsing (/who, joins, finals, party…)
src/tail.rs      log tailing + candidate path auto-detection
src/api.rs       UUID lookup, Hypixel v2 fetch, rate limits, anti-sniper
src/stats.rs     stats model, ratios, prestige, XP curve
src/threat.rs    threat-score heuristic + breakdown
src/session.rs   session snapshot/diff
src/config.rs    settings persistence (key redacted in Debug/logs)
src/demo.rs      labelled demo fixtures
src/hotkey.rs    Windows hotkeys (Ctrl+Alt+F9/F10) + alt-tab auto-hide
```

`cargo test` covers the log parser, ratios/zero denominators,
prestige tiers, XP curve, threat scoring, session diff, anti-sniper
templating/parsing, config round-trip + key redaction, and log
tailing/truncation.

---

<p align="center">
  <b>REFLAY</b> · made by refrased · <a href="https://refrased.dev">refrased.dev</a> · contact@refrased.dev<br>
  <sub>If it helped, star it ⭐ — that's how the next Bedwars player finds it.</sub>
</p>
