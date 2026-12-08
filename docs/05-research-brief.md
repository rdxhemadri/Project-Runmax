# Research brief: what elite practice actually does, and what Runmax took from it

This file exists so the feature list can be argued with. Every mechanism below is
either implemented, or listed under "rejected" with the reason. Nothing is here
because it demos well.

---

## 1. The control problem

A runner in motion has one fast, reliable output (**pace**) and two slow or
unreliable ones (**heart rate**, **perceived effort**). Elite practice is built
around that asymmetry:

* Norwegian threshold work is *lactate*-controlled, sampled every 1–3 reps, with a
  target of 2.0–4.5 mmol/L and a strong preference for the **lower** end of the
  band (Casado et al. 2021, *IJERPH*; *Sports Medicine* 2024 session-model
  review; Bakken's own guidance is "run right at or just below threshold").
* Everyone else — and every athlete without a meter — substitutes a proxy:
  pace at a known threshold, HR at a known threshold, or the talk test.

Runmax cannot measure lactate. So it does the next honest thing: it anchors
**pace** on the athlete's own threshold and uses HR as the *discipline* signal
rather than the control signal. That is exactly the substitution a coach with a
stopwatch makes, and it is why the coach corrects pace in seconds while it
corrects HR only after 20–45 s of persistence.

**Design consequence:** an intensity preset is a pace band + an HR band + an RPE
band describing the same physiological state (`intensity.rs`). The coach targets
the pace band, aims at the slow end for threshold-type work, and speaks up when
HR leaves the band.

## 2. The four things elite training actually optimises

1. **Volume below the first threshold.** 75–80 % of sessions in the easy domain
   (*Sports Medicine* 2024; Seiler 2010). The failure mode in amateur running is
   not too little hard work, it is easy runs conducted at moderate intensity.
2. **Time near, not above, threshold.** Double-threshold days exist to accumulate
   sub-threshold work without the recovery cost of HIT (*Sports Medicine* 2024;
   systematic review of the Norwegian method, *SJSP* 2024).
3. **A small amount of true speed.** Strides, hills, short reps — neuromuscular
   work that is cheap to recover from.
4. **Load that rises smoothly.** The strongest recent injury signal in runners is
   a single-session distance spike, not the acute:chronic ratio (BJSM 2025 cohort
   of 5,205 runners — see `03-coaching-science.md`).

Runmax encodes all four: presets that make Z1/Z2 the default, a threshold preset
that aims under LT2, a workout library with strides/hills/30-30, and a
session-spike flag as the headline load warning.

### Honest counter-evidence

A 2019 randomised trial in recreational runners (*Frontiers in Sports and Active
Living*) found **no significant difference** between a polarised (77/3/20) and a
threshold-emphasis (40/50/10) distribution when total volume was matched. So the
app does not claim polarised training is magic. It claims:

* easy running should actually be easy (this is a *compliance* problem the coach
  can fix in real time), and
* threshold work should not overshoot (also a real-time problem).

Those two claims survive the trial's result, because the trial controlled
intensity by prescription while the app controls it by feedback.

## 3. Pacing as a resource-allocation problem

This is where the "motorsport delta" idea becomes more than a metaphor.

Critical speed (CS) separates sustainable from depleting intensity. Distance
covered above CS is drawn from a finite reserve **D′** (typically 150–250 m for
runners). The reserve reconstitutes exponentially when you drop below CS, and the
reconstitution rate depends on how far below:

| Recovery intensity | τ (running) |
|---|---|
| light (< 75 % CS) | ≈ 119 s |
| moderate (75–90 % CS) | ≈ 190 s |
| heavy (> 90 % CS) | ≈ 336 s |

(2026 *Sports Medicine* scoping review of CS and D′ in running, summarising
Skiba's W′bal model adapted to running; the model predicted time-to-exhaustion in
over-ground intermittent running to within ~4 % in the 2019 *EJAP* study.)

That gives an implementable "fuel gauge":

```text
spend:    D' -= (v - CS) · dt          when v > CS
refill:   D' += (D'0 - D') · (1 - e^(-dt/τ))   otherwise
```

`delta.rs::DPrime` is that, with τ interpolated between the three published
anchors. `adaptive_target_pace` then applies three bounded corrections:

* reserve < 20 % with > 1 km to go → target eases up to 3 %;
* reserve > 60 % with < 600 m to go → target may sharpen 2 % (a kick you have
  paid for);
* current pace > 4 % slower than goal → concede up to 4 %.

Everything is clamped to ±6 %, because a coach that can move the target 20 %
mid-run is not coaching, it is flailing.

**Why this is not a gimmick:** it is the same mechanism used for real-time pacing
decisions in cycling (W′bal during a race) and it answers a question a runner
actually asks at 35 km — *can I afford this?* — with a model rather than a vibe.

## 4. The delta itself

Instantaneous pace error is noisy: at 1 Hz, consumer GPS moves ±10 s/km on a bad
stretch. A **cumulative** delta against a schedule (`expected time at this
distance` vs `clock`) averages that noise out and produces the one number that
matters late in a race: *the pace now required*.

`delta.rs::schedule_delta` returns:

* `delta_s` — seconds up/down on schedule,
* `projected_finish_s` — finish time, blending target (70 %) with current pace
  (30 %) so one fast kilometre cannot project a world record,
* `required_pace_s_per_km` — what the remainder now demands,
* `remaining_m`.

The coach speaks it at most every 2 minutes, and only when the error exceeds 5 s.
No cue is spoken when you are on schedule.

## 5. Zone discipline ("this is a Z2 run")

The most common real-world coaching intervention is not "go faster", it is "this
is supposed to be easy". Implemented as a separate check from the pace control
loop, because on a hilly course "on target pace" and "in zone 2" are different
questions:

* HR above the zone ceiling for 30 s → *"You are above Z2 Endurance at 168 bpm.
  Ease back to hold the zone."*
* HR below the floor for 45 s → *"Heart rate is under Z3 Steady. Build gradually
  into it."*
* Pace inside/outside the band → says by how many seconds per k.

The asymmetry (30 s up, 45 s down, 3–4 bpm hysteresis) is the HR lag, again:
HR falling is slower than HR rising, so demanding a correction on a falling HR
produces overshoot.

## 6. VDOT instead of a table

Daniels' VDOT is the most widely used pace prescription in the sport. Its public
form is three published equations, so Runmax solves them (`vdot.rs`) instead of
embedding a 60-row table:

```text
VO2(v)      = -4.60 + 0.182258·v + 0.000104·v²        (v in m/min)
%VO2max(t)  = 0.80 + 0.1894393·e^(-0.012778·t) + 0.2989558·e^(-0.1932605·t)
VDOT        = VO2(race v) / %VO2max(race t)
```

Solving for velocity at a fraction of VDOT gives E/M/T/I/R bands at any fitness
level, for ~1 KB of code and no staleness. Test anchor: 20:00 for 5 km → VDOT
49.8, T ≈ 4:16/km, R ≈ 3:42/km, which matches the published VDOT 50 row to a few
seconds.

## 7. Two more post-run numbers worth having

* **Aerobic decoupling (Pa:HR).** Compare speed:HR in the first and second half
  of a steady run. Above ~5 %, the pace was above the durable aerobic ceiling
  that day (Friel's test). Implemented in `record.rs`; deliberately crude (means,
  not integrals) because anything cleverer needs assumptions the app cannot
  verify.
* **CTL ramp rate.** Fitness points per week. The coaching rule of thumb is to
  stay under 5–8 points/week; Runmax computes the 7-day difference and flags >8.
  It is a heuristic, so it is shown as a number, not a verdict — same treatment
  as ACWR.

## 8. Deliberately rejected

| Idea | Why not |
|---|---|
| Generative "AI insight" summaries | Needs a server, a model and a privacy budget; does not change the next kilometre. |
| A "readiness score" from one night's HRV | The evidence does not support that confidence. Runmax uses a 7-day rolling lnRMSSD against a 60-day baseline and caps the effect at a 5 % pace slack. |
| A fixed 180 spm cadence target | A 1984 elite observation, not a prescription. The coach uses the athlete's own baseline and only flags an 8 % drop (fatigue), never a number. |
| Heat/humidity pace correction | Real effect, but needs a trustworthy ambient reading the phone does not have. Guessing 2 % from a weather API the app cannot call (no INTERNET permission) would be worse than silence. |
| Lactate-guided sessions | No sensor. Substituted with threshold-anchored pace + HR discipline, stated plainly in the UI copy. |
| Leaderboards / live segments | Need a backend and moderation; a different product. Local GPX segment matching is the offline-shaped version and remains on the roadmap. |
| Metronome / beat-synced pacing | Evidence supports auditory–motor entrainment (see `03`), but 1 Hz engine ticks cannot schedule audio precisely enough; a sloppy metronome is worse than none. Would need a native audio thread. |

## 9. What the implementation cost

| Feature | Where | Cost |
|---|---|---|
| 6 intensity presets + custom bands | `intensity.rs` | ~40 KB of Rust, no dependencies |
| Cumulative delta + D′ balance | `delta.rs` | ~30 KB, pure arithmetic |
| Adaptive target, zone guard, delta callouts | `coach.rs` | ~120 lines |
| VDOT paces + equivalence | `vdot.rs` | ~20 KB |
| 12 workout templates | `workout.rs` | data only |
| BLE HR pairing | `BleHr.kt` | ~170 lines, no dependency |

None of it added a library, a permission beyond Bluetooth, or a network call.
