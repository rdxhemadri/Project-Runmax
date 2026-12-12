# Feature parity and deliberate scope

Legend: **shipped** = implemented and covered by Rust tests · **next** =
designed, not yet coded · **no** = deliberately excluded (reason given).

## A. Recording (Strava free tier)

| Feature | Runmax | Notes |
|---|---|---|
| GPS run recording, distance, time, pace | shipped | Rust `filter` + `session`; 1 Hz, accuracy gated |
| Auto-pause with hysteresis | shipped | 0.45 m/s for 12 s, resume at 0.9 m/s |
| Laps / splits | shipped | per-km splits, partial final split |
| Cadence | shipped | hardware step counter, 1-min window |
| Heart rate | shipped | any BLE strap that pairs with Android; 0.4 IIR smoothing |
| Elevation gain | shipped | hysteresis on smoothed altitude |
| Map on recording screen | **no** | biggest battery/memory cost, adds nothing to pace control |
| Crash recovery of an in-progress run | shipped | `RunJournal`: the service appends every command it sends (~90 B per fix), and a fresh engine replays them after a kill; the app then offers to save or discard the run. Replay is tested to give the identical distance, time and pace |
| Screen lock / configurable HUD | next | one fixed HUD for now, on purpose |
| Export | shipped | GPX 1.1 + CSV written from Rust |
| Offline by default | shipped | no INTERNET permission |

## B. Analysis (Strava subscription tier)

| Feature | Runmax | Notes |
|---|---|---|
| Grade Adjusted Pace | shipped | effort model + Minetti model, both tested |
| Custom HR zones (5/6/7, LTHR, custom) | shipped | `zones.rs` |
| Pace zones from threshold pace | shipped | 6-zone speed-anchored model |
| Relative Effort | shipped | zone-weighted minutes |
| Fitness & Freshness (CTL/ATL/TSB) | shipped | 42/7-day EWMA |
| Training load (TRIMP + sRPE) | shipped | Banister + Foster |
| ACWR | shipped, flagged as weak | surfaced with a caveat + better session-spike rule |
| Session distance spike flag | shipped | BJSM 2025 rule (>10 % of 30-day longest run) |
| Best efforts / PRs | shipped | current run in `analysis::best_efforts`; cross-run PR delta on the saved card, stored per sport in `Prefs` |
| Power / pace curve | shipped (current run) | 5 s – 60 min from a model; a historical curve needs saved curves |
| Race predictions | shipped (library) | Riegel + critical speed / D′ |
| **VDOT training paces (E/M/T/I/R) from any race** | shipped | `vdot.rs`, equations not a table; `paces dist:… time:…` |
| **Race-time equivalence from VDOT** | shipped | bisection on the same equations |
| **Workout step analysis (target vs actual)** | shipped | `analysis::workout_compliance`; pace steps inside their band, shown on the saved card |
| **Aerobic decoupling (Pa:HR)** | shipped | `Activity::decoupling_pct`, 5 % coaching threshold |
| **CTL ramp rate flag (>8 points/week)** | shipped | `FitnessModel::ramp_rate_per_week`; shown on the Fitness screen from saved runs |
| **Estimated HR / zone without a strap** | shipped | `estimate.rs`: Daniels VO2 + Swain %HRR; labelled "est" in the HUD |
| **Estimated cadence without a step counter** | shipped | speed→cadence relation (Leacox 2025), labelled "est" |
| **Pace fade without HR** | shipped | `Summary::pace_fade_pct`; the honest stand-in for decoupling |
| **Heart-rate strap scanning** | shipped | BLE scan, not only bonded devices; bonded list shown first |
| **Fitness trend screen (CTL/ATL/ACWR/ramp)** | shipped | local 56-day load log + `report hist:…` |
| **VDOT paces screen** | shipped | `paces pace:…` or any race result |
| **Monotony / strain** | shipped | Foster 1998 |
| Readiness from HRV + RHR | shipped (library) | 7-day rolling lnRMSSD vs 60-day baseline |
| Strength training | no | different product; would triple the scope |
| Athlete Intelligence (generative summary) | no (by design) | needs an LLM and a server; the deterministic coach gives actionable text offline |
| AI chat | no | same |

## C. The live coach (the layer Strava's plan cues do not cover)

| Capability | Runmax |
|---|---|
| Continuous pace-vs-target delta, motorsport style | shipped |
| Spoken correction with magnitude ("12 s/km slow — pick it up") | shipped |
| Escalating urgency tiers (gentle / firm / hard) | shipped |
| Deadband + persistence + rate limit (no nagging) | shipped |
| Trend warning ("losing 4 s/km per minute") | shipped |
| HR-zone target with lag-aware instructions | shipped |
| Hill mode: target switches to grade-adjusted pace | shipped |
| Zone-breach reminders with hysteresis | shipped |
| Early-pace guard (negative-split protection) | shipped |
| Fatigue/fade detection vs first third | shipped |
| Relative cadence coaching (own baseline, never "180") | shipped |
| Goal progress + finish-time projection | shipped |
| Structured workout player with countdowns and auto-advance | shipped |
| Readiness-adjusted target (slower on depleted days) | next (engine ready) |
| Voice + beep only + minimal verbosity presets | shipped |
| Language/localisation of cues | next | strings are Rust `format!`, easy to template |
| **6 intensity presets (Z1–Z6) with pace + HR + RPE bands** | shipped | `intensity.rs`; sub-threshold bias on Z4 |
| **Custom zone: any pace band and/or HR band** | shipped | `ZoneGoal::custom`, `set zfast:… zslow:… zhrlo:… zhrhi:…` |
| **Cumulative schedule delta ("14 s down on 4:30 pace")** | shipped | `delta.rs`; spoken at most every 2 min, silent inside 5 s |
| **"Pace you now need" over the remaining distance** | shipped | `required_pace_s_per_km` |
| **D′ reserve model + adaptive target (bounded ±6 %)** | shipped | `DPrime`, `adaptive_target_pace` |
| **Zone-discipline reminder ("you are above Z2, ease back")** | shipped | separate from the pace loop; 30 s up / 45 s down persistence |
| **Hold-zone pace band warnings ("8 s/km inside Z2, slow down")** | shipped | |
| **RPE target (Borg CR10) resolved to a pace band** | shipped | `preset_for_rpe` |
| Voice says push / ease / hold / maintain explicitly | shipped | tiered cue text |

## C2. Training log and records (Strava's "You" tab)

| Feature | Runmax | Notes |
|---|---|---|
| Week recap | shipped | totals, active days, elevation, calories, effort, average pace, comparison with the previous week, weekly goal |
| Month recap | shipped | same totals, week-by-week bars |
| Year recap | shipped | month-by-month bars |
| All-time recap | shipped | last 12 months, lifetime totals |
| Per-sport breakdown | shipped | distance, time and run count per sport |
| Streak and best week | shipped | consecutive days, rolling seven-day distance |
| Personal records | shipped | 1 km, 1 mile, 5 km, 10 km per sport, kept on the phone |
| Per-kilometre splits | shipped | on the saved card, with elevation per split in the engine |
| Recent runs list | shipped | last 10, with date, sport, distance and time |
| Weekly distance goal | shipped | set in Athlete setup, progress in the week recap |
| Photos, gear, route map thumbnails | no | needs storage and a map; the GPX file is the record |
| Year-in-review share card | next | the numbers exist; an image export does not |

## D. Social / network features

| Feature | Runmax |
|---|---|
| Feed, kudos, comments, clubs, challenges, group events | no | needs a backend and a moderation surface |
| **Segments (your own routes)** | shipped | `segment.rs`: a finished run's route is thinned to ~400 points and kept; every later run is matched against it by projecting the track onto the route (25 m tolerance, 90 % coverage, forward only) and the fastest pass is the best time. Shown on the Fitness screen. |
| Segments with leaderboards, Live Segments, Local Legends | no | KOM/QOM and Local Legends need a server with other athletes' data |
| Route builder, community routes, heatmaps | no | need Strava's aggregate activity dataset |
| Beacon / live location sharing | no | safety-relevant; doing it badly is worse than not doing it |
| Heatmaps, suggested routes, 3-D flyover | no | server/data product |

## E. Device / platform

| Feature | Runmax |
|---|---|
| Android 7.0 (API 24) and up | shipped |
| arm64 + armv7 + x86_64 | shipped |
| No Play Services dependency | shipped |
| Health Connect write of exercise/distance | next | needs the Health Connect client (adds ~200 KB) |
| **BLE heart-rate strap pairing** | shipped | `BleHr.kt`: standard 0x180D/0x2A37, bonded-device picker, no dependency |
| **12 workout templates** | shipped | easy, long, tempo, threshold, intervals, norwegian 4×4, 30/30, cruise, hills, fartlek, strides, freeform |
| Watch companion | no | out of scope |
