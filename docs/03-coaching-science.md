# Coaching engine: what the evidence supports, and what we built

Every rule in `core/runmax-engine` exists because a source supported it or
because testing showed the naive version was wrong. This file records the
reasoning so the coach can be argued with, not just trusted.

---

## 1. Intensity zones

**There is no universal zone system.** A 2025 review of the concept
([SEMS Journal](https://sems-journal.ch/15955)) is blunt: physiology gives three
domains separated by two thresholds, and the 5- and 7-zone scales are practical
refinements of those three.

* Domains: moderate (below LT1/VT1), heavy (LT1→LT2/MLSS), severe (above
  LT2 up to VO₂max).
* The 5-zone scale used by Norwegian federation practice, and reported by
  Seiler (2010, *IJSPP*) and the Norwegian session-model review
  ([Sports Medicine 2024](https://link.springer.com/article/10.1007/s40279-024-02067-4)):

| Zone | %HRmax | %VO₂max | Lactate mmol/L | Borg 6–20 |
|---|---|---|---|---|
| 1 | 60–72 | 50–65 | <1.5 | 10–12 |
| 2 | 73–82 | 66–80 | 1.5–2.5 | 13–14 |
| 3 | 83–87 | 81–87 | 2.5–4.0 | 15–16 |
| 4 | 88–92 | 88–93 | 4.0–6.0 | 17–18 |
| 5 | >93 | 94–100 | 6.0–10.0 | 18–19 |
| 6 (optional) | — | — | >10 | 19–20 |

Accuracy of fixed anchors is limited: a 2025 study in *Eur J Appl Physiol* found
**no single fixed percentage put all recreational runners in the same domain**,
and recommended ~85 % HRmax / 75 % vPeak as the best population approximation for
the heavy domain. That is why Runmax lets you anchor zones on **measured**
threshold pace/HR rather than only on 220−age.

What we implement (`zones.rs`):

* `norwegian_hr(max_hr)` — the table above, 5 zones.
* `seven_hr(max_hr)` — Strava-style 7-zone %HRmax granularity.
* `lthr5(lthr)` — anchored on lactate-threshold HR, which is far more stable
  day-to-day than a percentage of an estimated maximum.
* `pace6(threshold_pace)` — 6 pace zones anchored on threshold/critical speed.
  Bounds are stored as **speeds** internally because pace is a reciprocal;
  storing ascending pace bounds silently maps threshold pace to zone 1 (a bug we
  hit and now test against).
* `custom_hr` / `custom_pace` for anything else.

## 2. Critical speed, D′ and race prediction

Critical speed is the boundary between heavy and severe intensity and can be
estimated from two or more field efforts without a lab
([Sports Medicine scoping review, 2026](https://link.springer.com/article/10.1007/s40279-026-02410-x)).
The two-parameter model is `d = CS·t − D′`; a linear regression of distance on
time gives both parameters. That is `load::critical_speed`, tested against a
synthetic line with known CS/D′.

Two-point estimates are noisy — the same literature warns CS is not identical to
MLSS or LT2 — so we present CS as a *training anchor*, not a physiological fact.
Race equivalence uses Riegel's `t₂ = t₁·(d₂/d₁)^1.06`, which is the standard
coaching rule of thumb and needs no table.

## 3. Grade-adjusted pace

Two models, both exposed:

* **Minetti (2002)**, *J Appl Physiol* 93:1039–1046: cost of running
  `Cr(g) = 155.4g⁵ − 30.4g⁴ − 43.3g³ + 46.3g² + 19.5g + 3.6` J·kg⁻¹·m⁻¹, with
  its minimum around −10 % and a known tendency to over-reward steep descents by
  up to 3×.
* **Effort model** used by the live coach: a quadratic in grade with the
  downhill limb capped, because runners brake on steep descents rather than
  accelerate. Strava's published 2017 model is HR-derived and behaves the same
  way (peak benefit near −10 %, rebounds past ~−18 %), and independent
  reverse-engineering work documents the same shape.

Why the coach needs the *inverse*: on a climb, telling someone to "hold 5:00/km"
is wrong. `pace_for_grade()` converts a flat target into the pace that costs the
same effort on the current gradient, and the cue says so.

## 4. Pacing strategy

Even or slightly negative splits beat positive splits across distances, and the
classic failure mode in amateur racing is going out too fast. Two concrete
consequences in the engine:

* **Early-pace guard**: after 3 minutes, if pace is >6 % faster than target the
  coach says "you are well ahead of target — bank the energy".
* **Fade detection**: pace dropping >5 % versus the first two minutes, after
  10 minutes, triggers a form/turnover cue. This is deliberately conservative so
  it does not fire on a normal hill.

Target band defaults: ±8 s/km, i.e. ±2.7 % at 5:00/km. Tighter than ~5 s/km
produces constant correction on consumer GPS; looser than ~15 s/km is not a
target.

## 5. Auditory feedback: what actually works

The research says audio helps, but mainly through **auditory–motor
synchronisation** and reduced perceived effort, not through information volume:

* Running to a metronome or beat-matched music at the athlete's cadence
  increased time-to-exhaustion in a controlled trial
  ([PLOS ONE 2013](https://journals.plos.org/plosone/article?id=10.1371/journal.pone.0070758)).
  Metronome and music were equally effective for performance; music lowered RPE.
* Step-based (not stride-based) acoustic pacing gives more stable
  auditory–motor coordination ([Brain Sci 2020](https://www.mdpi.com/2076-3425/10/5/273)).
* Step-adaptive sound guidance can more than double locomotor–respiratory
  coupling in novice runners ([Frontiers 2023](https://www.frontiersin.org/journals/sports-and-active-living/articles/10.3389/fspor.2023.1112663/full)).
* Wearable real-time form feedback changed biomechanics in some sessions but did
  not improve running economy at 6 months
  ([Van Hooren 2024](https://onlinelibrary.wiley.com/doi/10.1111/sms.14565)) — a
  reminder that feedback is a *tool for the session*, not a transformation.

Design decisions that follow:

1. **Sparse, high-value cues.** 12 s minimum gap, same-kind cooldown 45 s,
   5 s persistence before speaking. Nagging trains athletes to tune out.
2. **Numbers in the athlete's own units.** "12 seconds per k slow" is
   actionable; "pace deviation detected" is not.
3. **Escalate meaning, not volume.** Three tiers, roughly constant word count.
4. **Beep before urgent cues** so the message is noticed over music, and duck
   audio via `USAGE_ASSISTANCE_NAVIGATION_GUIDANCE`.
5. **Never during the first seconds of a change.** HR lags 30–90 s; after an
   instruction the coach goes quiet for 45 s instead of stacking demands.

## 6. Heart-rate guidance and its lag

HR is a *response* variable: it lags a pace change by 30–90 s and drifts upward
at constant pace (cardiac drift). So:

* Pace is the control variable; HR is used for zone targets and for breach
  warnings, with 20 s (high) / 45 s (low) persistence and 3–4 bpm hysteresis.
* When the target is an HR zone, the coach says "build it up gradually" rather
  than "push harder", because pushing on a lagging signal causes overshoot.
* Custom zones anchored on LTHR are preferred over %HRmax for the same reason.

## 7. Interval prescription defaults

* To maximise time ≥90 % VO₂max, work at **90–100 % of maximal aerobic speed**
  in bouts of 3–5 min, which is the range sustainable for 4–7 min
  ([Appl Physiol Nutr Metab 2024](https://cdnsciencepub.com/doi/10.1139/apnm-2023-0603)).
* The Norwegian 4×4 protocol: 4 × 4 min at 85–95 % HRmax / ~95 % MAS, 3 min
  active recovery; it produced larger VO₂max gains than two sprint-interval
  protocols in well-trained men ([Hov 2023](https://onlinelibrary.wiley.com/doi/10.1111/sms.14251)).
* Intensity distribution in elite endurance sport is roughly **~80 % low / ~20 %
  high** by session ([GSSI review](https://www.gssiweb.org/docs/default-source/sse-docs/sse_249.pdf),
  Seiler 2010; a 2024 meta-analysis of polarized training found ~81 % LIT).

`workout::template` therefore ships: `easy` (40 min Z2), `tempo` (20 min at
threshold +15 s/km), `intervals` (5 × 1 km at 5 k pace, 90 s jog). Deliberately
few: three templates that match the evidence beat thirty that do not.

## 8. Load, fitness and injury flags

* **TRIMP** (Banister): `minutes · HRr · a·e^(b·HRr)`, a/b = 0.64/1.92 male,
  0.86/1.67 female.
* **sRPE** (Foster 2001): RPE × minutes; correlates r = 0.75–0.90 with
  HR-based load ([Haddad 2017](https://pmc.ncbi.nlm.nih.gov/articles/PMC5673663)).
* **CTL/ATL/TSB**: 42-day and 7-day EWMA; TSB = CTL − ATL. Starting both from
  zero matters — seeding with day one's load makes a new athlete look trained.
* **ACWR**: implemented, but presented as a *weak* signal. A 2025 BJSM cohort
  (5,205 runners, 588k sessions) found injury rate rose with **single-session
  distance spikes** (HRR 1.5–2.3) and found *no positive* ACWR dose-response.
  So the app's headline load warning is `session_spike_ratio > 1.10` versus the
  30-day longest run, and ACWR is shown as context only.
* **Readiness**: 7-day rolling lnRMSSD against a 60-day baseline, plus resting-HR
  delta and sleep. HRV-guided training mainly helps by *reducing unplanned
  high-intensity work on bad days* ([Düking 2020](https://onlinelibrary.wiley.com/doi/full/10.1111/sms.13802)),
  and typical decision rules in the literature are exactly "ΔRMSSD ≤ −20 % →
  drop a zone" — which is what `ReadinessBand::pace_slack()` implements, capped
  at a 5 % slowdown rather than a rest day from one bad reading.

## 9. Cadence: the "180" myth

180 spm comes from counting elite runners at the 1984 Olympics; it was never a
prescription for recreational runners at easy pace. A 2026 narrative review
([Sports Med Open](https://link.springer.com/article/10.1186/s40798-026-01120-y))
states plainly that no fixed cadence is universally optimal and that habitual
form should be preserved unless change is warranted. A systematic review of 18
studies finds a **5–10 % increase above the runner's own cadence** reduces
loading, with auditory cueing helping adherence.

Therefore the coach never says "180". It learns the athlete's own baseline while
they run steadily and speaks only when turnover drops >8 % below it — which is a
fatigue cue, not a form lecture. This replaced the initial absolute-threshold
implementation after reading the evidence.

## 10. Things we chose not to build

* **Generative "insights"** about a run. Athlete Intelligence-style summaries
  need a server, a model and a privacy budget, and they do not change the next
  kilometre. A deterministic coach does.
* **Leaderboards and social feeds.** Network effects, moderation and a backend:
  a different product, not a feature.
* **A map on the recording screen.** Costs battery and memory, tells you nothing
  about pace.
* **A "recovery score" from a single night's HRV.** The evidence does not
  support that confidence level.
