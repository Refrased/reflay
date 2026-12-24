# REFLAY — personal Hypixel Bedwars overlay

A dark, glassy Bedwars stats overlay in Rust (egui) — always-on-top
by default so it stays over Minecraft, toggleable in the header
(**On top**) or Settings if you'd rather have a normal window.
Open source (MIT). **made by refrased** · refrased.dev

It tails your Minecraft `latest.log`, loads the roster from `/who`,
fetches public Hypixel stats, and shows star/prestige, threat score,
Index, FKDR, finals, WLR, wins, BBLR, winstreak and session time —
sortable, per mode (Overall / Solo / Doubles / 3s / 4s / 4v4) — plus
your own session stats. Inspired by the feature ideas of Cubelify,
Abyss and stat trackers; no code, assets or branding copied from any
of them, and the threat score is REFLAY's own heuristic (below).

## Build (Windows)

You need Rust (rustup, MSVC toolchain) + VS C++ Build Tools — the same
setup VALOTRACK used.

1. Extract the zip anywhere, e.g. `C:\REFLAY\`
2. Double-click **`build.bat`** (it runs `cargo build --release`)
3. Run **`target\release\reflay.exe`**

First build downloads crates and takes a few minutes. Later builds are
fast; don't delete `target\` between updates unless you want a full
rebuild.

## First-run setup

REFLAY opens Settings automatically when no API key is saved.

1. **API key** — get a development key at
   [developer.hypixel.net](https://developer.hypixel.net), paste it
   into Settings → Hypixel API key, hit **Test Key** (fetches your
   own player stats with the key and shows the exact HTTP result +
   rate-limit remaining — API v2 has no key-info endpoint, so this is
   a real end-to-end check; it needs your IGN set below). The field is masked; the key is stored **only** on
   your PC in `%LOCALAPPDATA%\REFLAY\config.json`, never in the source
   or zip, and is sent only as a header to `api.hypixel.net`.
   - Dev keys **expire after a few days** — if Test Key says
     HTTP 403, regenerate. For a permanent key, apply for a
     personal/production key on the same dashboard.
   - **Clear Key** removes it from this PC. Never paste your key into
     chats, code or screenshots — if you have, regenerate it.
2. **Your IGN** — prefilled as `obfuscating` (editable in Settings;
   used for the ME tag, CALL detection and session stats), then
   **Fetch my stats / session**.
3. **Log path** — REFLAY auto-detects `latest.log` from candidate
   locations (vanilla/Forge/Fabric `.minecraft\logs`, Lunar
   `.lunarclient\offline\multiver\logs`, Badlion and Feather
   candidates). The status line always shows exactly which file is
   being tailed. These are *candidates*, not guarantees — client
   layouts change between versions. If it says "not found", open
   Settings → Minecraft log, expand "Candidate paths checked", and
   paste your real `latest.log` full path into the custom-path field.
4. **Demo** button previews the whole UI with invented, clearly
   labelled demo players — no key or log needed. Demo data never mixes
   into the live roster, cache or your session.

## Playing with it

- Play Minecraft in **windowed or borderless** mode. Exclusive
  fullscreen covers every overlay, REFLAY included.
- **Pregame names are obfuscated by Hypixel**, so no overlay can list
  the lobby before the game starts. When the game starts, type
  **`/who`** — REFLAY reads the `ONLINE:` response from your log and
  loads everyone. Joins/quits after that update the roster live.
- Also parsed from the log: final kills (row greys out, or auto-remove
  if you enable it), bed destructions (status line), `/party list`
  (PARTY tags), and players who say your IGN in chat (CALL tag,
  toggleable). Returning to a lobby can clear the roster (toggleable).
- Drag the window by the **REFLAY** title. Resize from the ◢ corner.
  Opacity slider is in the top bar and Settings.
- **Alt-tab auto-hide** (on by default, Settings checkbox to turn
  off): REFLAY hides itself ~half a second after you alt-tab away
  from Minecraft and comes back when Minecraft — or REFLAY itself,
  e.g. clicking Settings — is in front again. Detection is the
  foreground window's title (Minecraft / Lunar Client / Badlion /
  Feather) or process (`javaw.exe`/`java.exe`), polled every
  250 ms with a 2-poll debounce so it doesn't flicker mid-alt-tab.
  Manual hide is separate: if you hid REFLAY with **Ctrl+Alt+F10**
  or the Hide button, alt-tabbing back will *not* resurrect it;
  press Ctrl+Alt+F10 again to show it (that also overrides an
  auto-hide until you're back in Minecraft). Click-through state
  survives hide/show. Windows only.
- **Click-through** button: mouse passes through to Minecraft.
  **Ctrl+Alt+F9** toggles it back (Windows global hotkey, works while
  Minecraft is focused); **Ctrl+Alt+F10** hides/shows the overlay.
  If the hotkeys are taken by another app, focus REFLAY (Alt+Tab) and
  press **Esc** or **F8** to turn click-through off.
- Click any column header to sort; click again to flip direction.
  Columns can be toggled in Settings. Manual add box accepts several
  names separated by commas. Refresh re-fetches everyone (normal
  fetches use a 5-minute per-player cache, max 4 concurrent, with
  rate-limit backoff shown in the status line).

## Threat score (read this before trusting it)

The Threat % is **REFLAY's own transparent heuristic over public
stats — not Cubelify data and not a sniper database.** Hover any %
for the exact breakdown. Factors: high FKDR; low star + high FKDR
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
people have argued both ways for years. REFLAY only reads your own
log file and public API stats — it does not modify the game, inject,
or automate anything — but use it at your own risk and your own
judgement.

## Troubleshooting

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
- **Crash** — send `crash.log` (next to the exe and in
  `%LOCALAPPDATA%\REFLAY\`).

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

REFLAY · personal overlay · made by refrased
