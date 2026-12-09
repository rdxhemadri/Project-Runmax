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

## 10. The anaerobic reserve model (D′) and adaptive pacing

Critical speed separates sustainable from depleting running. Distance covered
above CS comes out of a finite reserve **D′**, and the reserve refills
exponentially only while you are below CS — faster the easier you go:

| Recovery intensity | τ |
|---|---|
| light (< 75 % CS) | ≈ 119 s |
| moderate (75–90 % CS) | ≈ 190 s |
| heavy (> 90 % CS) | ≈ 336 s |

(2026 *Sports Medicine* scoping review of critical speed and D′ in running,
summarising the running adaptation of Skiba's `W'bal` model. The over-ground
version predicted time-to-exhaustion within ~4 % in the 2019 *EJAP* intermittent
running study; the original cycling constants are `τ = 546·e^(-0.01·D_CP) + 316`,
from Skiba et al. 2012. **The two disagree**: the running review's `372·e^(-0.02·D)`
and the cycling `546·e^(-0.01·D)` are not interchangeable, which is why Runmax
uses the three published running anchors directly and interpolates, rather than
borrowing the cycling equation.)

What the coach does with it (`delta.rs`):

1. **Spend:** `D′ -= (v − CS)·dt` while above CS.
2. **Refill:** `D′ += (D′₀ − D′)·(1 − e^(−dt/τ))` while below.
3. **Adjust the target**, bounded:
   * reserve < 20 % with > 1 km to go → ease up to 3 %;
   * reserve > 60 % with < 600 m to go → sharpen up to 2 %;
   * currently > 4 % slower than goal → concede up to 4 %;
   * never outside ±6 % of the stated goal.

Why bound it: an athlete who is 3 km from the end with an empty tank needs a
target they can actually hit, not a lecture. But a coach that moves the target
20 % mid-run is not coaching. ±6 % is the largest change that still reads as
"same session, adjusted" rather than "give up".

**Honest limit:** D′ from a two-point CS estimate is noisy, and the model is
validated for time-to-exhaustion, not for predicting a finishing time. It is used
as a risk signal and a bounded target adjustment — never as a race prediction.

## 11. The cumulative delta, and why it beats instantaneous pace error

At 1 Hz, consumer GPS produces ±10 s/km swings on bad stretches. An
instantaneous error therefore says "you are 14 s/km slow" when nothing has
changed. A cumulative delta — *expected time at this distance versus the clock* —
integrates that noise away, and it is the only form that yields the number a
runner needs late in a race: **the pace now required**.

Projection deliberately blends target (70 %) with current pace (30 %). Pure
extrapolation of current pace turns one fast kilometre into a world record and
one slow one into a disaster; the blend moves toward reality without
overreacting to a single split.

## 12. VDOT: paces from equations, not a table

Daniels' system is public arithmetic (`vdot.rs`):

```text
VO2(v)     = -4.60 + 0.182258·v + 0.000104·v²
%VO2max(t) = 0.80 + 0.1894393·e^(-0.012778·t) + 0.2989558·e^(-0.1932605·t)
VDOT       = VO2(race v) / %VO2max(race t)
```

Solving the quadratic for the velocity at a fraction of VDOT produces the E/M/T/I/R
bands at any fitness level. A 20:00 5K evaluates to VDOT 49.8, T ≈ 4:16/km and
R ≈ 3:42/km; the published VDOT 50 row is T 4:14 and R 3:38, so the equations
reproduce the table within a few seconds without carrying it.

Caveats stated in the UI: VDOT assumes a maximal, well-paced effort, and a time
trial inside a training week underestimates fitness.

## 12b. Phone-only mode: what a phone can infer, and what it must not claim

Most runners have no strap and no watch. A phone still knows speed, grade, step
count and time, so it can support a useful estimate of the *work* being done,
and it must label it as an estimate. `estimate.rs` implements this chain:

1. **Oxygen cost** — Daniels' running equation with ACSM's uphill term:
   `VO2 = −4.60 + 0.182258·S + 0.000104·S² + 0.9·S·G`, S in m/min, G downhill
   clamped to zero (the equations do not model negative grade).
2. **Fraction of VO2max** — `VO2 / VDOT`, where VDOT comes from the athlete's
   own threshold pace treated as a 60 min effort. Using ACSM's flat
   `0.2·S + 3.5` here would overstate the fraction by ~20 % at 12 km/h, because
   ACSM and Daniels assume different running economy; one equation keeps the
   chain consistent.
3. **Heart-rate reserve** — Swain et al. 1998 treadmill regression:
   `%HRR = 1.10·%VO2max − 6.1`, clamped to 15–100 %.
4. **Karvonen** — `HR = rest + %HRR·(max − rest)`.
5. **Cardiac drift** — +0.15 %/min after 10 min (measured +7 % over a 60 min
   treadmill run; 2–3× larger in heat, which the app cannot see, so it does not
   claim to correct for it).

Honesty budget: a generic speed→HR model has ~14–17 bpm between-person error
(Kim 2016); with the athlete's own threshold and max HR it is closer to 7–10 bpm,
and within-run relative changes are good to a few bpm. The HUD therefore prints
`est` beside the number and the coach keeps controlling *pace*, never the
estimated heart rate. Estimated values are never written into the activity
samples, so they cannot leak into decoupling, average HR or a personal best.

Cadence uses the measured self-selected relation (169 spm at 2.68 m/s, 178 spm
at 3.83 m/s; Leacox et al. 2025) only when no step counter exists, and is also
labelled. Without HR, decoupling is impossible; the app reports **pace fade**
(first versus second half speed) instead, which is a fact about the run rather
than a guess about the heart.

## 13. Two post-run numbers that earn their place

* **Aerobic decoupling (Pa:HR).** First-half versus second-half speed:HR ratio.
  Above ~5 % on a steady run, the pace exceeded the durable aerobic ceiling for
  that day (Friel's test). Implemented with means, not integrals, and with a
  120-sample minimum, because anything cleverer needs assumptions the app cannot
  verify.
* **CTL ramp rate.** Fitness points per week; the coaching heuristic is to stay
  under 5–8. Runmax computes it as a 7-day difference and flags >8 with the same
  "context, not verdict" treatment as ACWR.

## 14. Six zones: what the sixth one is for

Strava ships a 5-band UI over a 7-colour scale; Norwegian practice uses 5 bands
with the threshold domain split by *lactate*, not by %HRmax. Runmax's 6 presets
split the easy domain (Z1/Z2) and the threshold domain (Z3/Z4), which is the
split that matters for the two coaching interventions above:

* **Z1 vs Z2** because "easy" has a ceiling and most amateurs exceed it;
* **Z3 vs Z4** because steady/marathon work and true threshold work need
different targets, and overshooting threshold costs recovery without adding
adaptation (Bakken: aim at the lower end; *Sports Medicine* 2024).

Bounds in `intensity.rs` are pace multiples of the athlete's own threshold plus
HR fractions of their own HRmax, so the presets move with the athlete instead of
with a population table.

## 15. Things we chose not to build

* **Generative "insights"** about a run. Athlete Intelligence-style summaries
  need a server, a model and a privacy budget, and they do not change the next
  kilometre. A deterministic coach does.
* **Leaderboards and social feeds.** Network effects, moderation and a backend:
  a different product, not a feature.
* **A map on the recording screen.** Costs battery and memory, tells you nothing
  about pace.
* **A "recovery score" from a single night's HRV.** The evidence does not
  support that confidence level.
