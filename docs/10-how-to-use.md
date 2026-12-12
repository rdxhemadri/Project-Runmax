# How to use Runmax

Runmax is one screen. You start it, you run, you stop it. Everything is on the
phone: no account, no sign-in, no internet.

## 1. Install

Open the [Releases page](https://github.com/rdxhemadri/Project-Runmax/releases/latest)
on the phone, download the **universal** APK, and open it. Android asks to allow
installs from this source; allow it. The universal APK works on every supported
phone (Android 7.0 and newer, arm64, armv7, x86_64).

```bash
adb install -r -g app/build/outputs/apk/debug/app-universal-debug.apk
```

`-g` grants the runtime permissions at install time. Without it, Android asks on
first start.

## 2. First start

Grant the two permissions the app asks for:

- **Location, while in use** — a run cannot be recorded without it.
- **Physical activity** (Android 10 and newer) — the step counter gives cadence.
- **Notifications** (Android 13 and newer) — the recording notification.

Android 12 and newer also asks for **Nearby devices**. That is only for a chest
strap heart-rate monitor. You can say no; the app then estimates heart rate and
cadence from speed and grade, and labels them `est`.

## 3. Set your numbers

Tap **SETTINGS**. The two fields that change everything:

| Field | Meaning | Good starting value |
|---|---|---|
| Threshold pace | the pace you could hold for about an hour, `mm:ss` per km (or per mile if units are `mi`) | your 10 km pace plus 15–20 s |
| Target pace | the pace you want today | threshold pace plus 30–60 s |

Also there: sport, units, max and resting heart rate, weight, target cadence, goal
distance, HR zone preset, coach mode (`pace`, `hr`, `free`), verbosity (0 quiet
to 3 chatty), workout, intensity zone 1–6, adaptive pacing, delta callouts, and
the heart-rate strap picker.

Press **Save**. Nothing leaves the phone.

## 4. Run

1. Press **START**. A notification appears; the screen shows pace, time and
   distance. Keep the app in the background if you like, or lock the screen.
2. Listen. The coach speaks only when it matters: when you are off the schedule,
   above or below the zone, drifting, or at a split.
3. Press **PAUSE** at a crossing, **RESUME** when you go.
4. Press **STOP** at the end. The run is saved at once, with a summary card.

The summary card shows distance, time, average pace, calories, grade-adjusted
average, best efforts (1 km, 1 mile, 5 km, 10 km), estimated power and FTP, and a
PR delta when you beat an earlier run.

If Android kills the app mid-run (low memory, a crash, a forced stop), the next
start asks **"Unfinished run — keep what was recorded?"**. *Save it* replays the
journal and saves the run; *Discard* throws it away.

## 5. See the analysis

Tap **FITNESS**. It shows, from your own data only:

- **Training paces (VDOT)** from threshold pace, or from a real race result you
  type in.
- **Fitness trend**: CTL (fitness), ATL (fatigue), weekly ramp, ACWR, with a
  warning when the ramp is too steep.
- **Segments**: your own saved routes and your best time on each.
- **Best efforts** of the last run, and **power** if it was a ride.
- **Decoupling** or **pace fade** for the last run.

## 6. Training log

Press **LOG** under the start button. Four tabs: **WEEK**, **MONTH**, **YEAR**,
**ALL**.

- Distance, time, runs, active days, elevation, calories, Relative Effort and
  average pace for the period.
- Comparison with the period before.
- Bars by day, week or month.
- Per-sport totals, streak, best week and your personal records.
- The last 10 runs, newest first.

Set a weekly distance goal in **SETTINGS** to see progress in the week tab.
Everything stays on the phone.

## 7. Make a segment

Finish a run. Open **FITNESS**, find **SEGMENTS**, press **Save last route as a
segment**. The app keeps a thinned copy of the route (about 400 points) and names
it `Route 1`, `Route 2`, and so on. Run the same route again and the app matches
your track against it and keeps the fastest time. There is no leaderboard: the
comparison is with your own earlier runs.

## 8. Export

Every saved run writes a GPX file under
`Android/data/ai.runmax/files/activities/` on the phone storage. Copy it into any
other app or service you use. Nothing is uploaded by Runmax.

## What to expect, honestly

- **No map.** Pace control does not need one, and a map is the largest battery
  cost in apps like this.
- **GPS is noisy.** Pace smooths over about 15 s. A first kilometre on a narrow
  street can read short.
- **Heart rate and cadence are estimates** without a strap; they are labelled
  `est`. A chest strap that follows the Bluetooth heart-rate standard works.
- **Voice output** uses the phone's own text-to-speech. Install a speech engine
  in Android settings if you hear nothing.
- **Battery**: roughly 4–6 % per hour on a 2020 phone, from GPS and the screen.
- **No account, no sync, no web dashboard.** The phone is the whole product.

## If something looks wrong

Open an issue with the phone model, the Android version and what you did. The
project has an emulator check for recording, crash recovery and the Fitness
screen on Android 7 and Android 14, so a bug that only appears on a real phone is
still useful to report.
