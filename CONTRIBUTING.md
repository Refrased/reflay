# Contributing to REFLAY

Thanks for looking. REFLAY is a small Rust + egui overlay; contributions
that keep it small, fast and honest are very welcome.

## Ground rules

- **Never commit an API key** (yours or anyone's), config files, logs
  with real player data, or screenshots showing a key. Keys live only
  in `%LOCALAPPDATA%\REFLAY\config.json` on the user's PC.
- No telemetry, no accounts, no phoning home. REFLAY talks to Mojang
  profile lookup, `api.hypixel.net`, and an optional user-set
  anti-sniper URL — nothing else.
- Threat score changes must stay transparent: if a factor affects the
  score, it shows in the hover breakdown, and the README's heuristic
  description gets updated in the same PR.
- No copied code/assets/branding from other overlays. Feature ideas are
  fine; implementations must be original.

## Dev setup

```sh
git clone https://github.com/Refrased/reflay
cd reflay
cargo test          # 38 unit tests: parser, stats, threat, session, config
cargo run           # opens the overlay; hit Demo for labelled demo data
```

Windows is the target platform (global hotkeys, alt-tab auto-hide and
click-through are Windows-only); the app builds and tests on Linux too.

## Good first issues

- Log-path candidates for more clients/launchers (with evidence of the
  real path layout).
- Parser fixtures for chat formats REFLAY doesn't handle yet — paste a
  redacted log line in the issue.
- Column/stat additions that come from the public Hypixel API only.

## PR checklist

- `cargo test` green; new parsing/scoring logic comes with tests.
- README updated if behaviour, hotkeys or settings changed.
- No new dependencies without a reason in the PR description.

Questions: open an issue, or contact@refrased.dev.
