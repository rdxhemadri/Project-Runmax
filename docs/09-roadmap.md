# Roadmap and open work

This is the honest list, newest first. An item is `open` until a test and a
merged pull request say otherwise. `docs/02-feature-parity.md` holds the full
feature table; this page holds the work.

## Ready to start

| Item | Where | Size | Notes |
|---|---|---|---|
| Weekly training log screen | `MainActivity.showInsights()`, `Prefs.dailyLoads` | small | Seven-day table: distance, time, load. Pure placement of data that already exists. |
| Localise the coach cues | `coach.rs`, `session.rs` | medium | Cues are Rust `format!`. A phrase table with English first. |
| Barometric altitude | `RecordService.kt`, `filter.rs` | medium | `TYPE_PRESSURE` when the phone has it; GPS altitude otherwise. |
| Release signing guide | `docs/` | small | Keystore, `assembleRelease`, install. No code. |
| Health Connect export | `RecordService.kt` | medium | Exercise session + distance, `SDK_INT` gated. |
| Segment tests: loop, self-crossing, reverse direction | `segment.rs` | small | The matcher is forward-only today; a reverse run must not match. |
| Readiness-adjusted target | `session.rs`, `readiness.rs` | medium | Engine has the model; the target does not use it yet. |

## Decided against, with the reason

| Item | Why not |
|---|---|
| Feed, kudos, clubs, challenges | Needs a backend and moderation. |
| Segment leaderboards, KOM/QOM, Local Legends | Needs other athletes' data. Local segments are the honest version. |
| Maps on the recording screen | Biggest battery and memory cost in the original app, adds nothing to pace control. |
| AI summaries and chat | Needs a server and an LLM; the deterministic coach gives actionable text offline. |
| Heatmaps, route builder, flyover | Needs Strava's aggregate dataset. |
| Single-night "recovery score" | Not defensible from one night of data. Readiness uses a 7-day baseline. |
| "180 spm" cadence rule | No evidence it applies to every runner; coaching is relative to your own baseline. |

## Known limits

- The app has not been run on a physical phone by the maintainer. The emulator
  workflow covers recording, crash recovery and the Fitness screen on Android 7
  and Android 14. TTS voice output and BLE strap pairing are compiled, not
  observed in CI.
- No release signing yet, so builds are unsigned or debug-signed.
- Segment matching is forward-only and needs 90 % route coverage; a partial pass
  does not count.
