package ai.runmax

import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.graphics.Typeface
import android.os.Build
import android.os.Bundle
import android.text.InputType
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import ai.runmax.core.Hud
import java.util.Locale

/**
 * The only screen.
 *
 * Built in code, not XML, and with framework widgets only: no layout inflater
 * work, no AppCompat, nothing to intialise on a slow 2016 phone. All numbers are
 * formatted by the Rust engine; this class just places strings.
 */
class MainActivity : Activity() {

    private lateinit var paceView: TextView
    private lateinit var coachView: TextView
    private lateinit var timeView: TextView
    private lateinit var distView: TextView
    private lateinit var gridView: TextView
    private lateinit var targetView: TextView
    private lateinit var statusView: TextView
    private lateinit var primaryButton: Button
    private lateinit var stopButton: Button
    private var running = false
    private var paused = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        Prefs.init(this)
        setContentView(buildUi())
        offerRecovery()
        requestPermissionsIfNeeded()
    }

    /**
     * A run that Android killed is still on disk. Ask before the athlete starts a
     * new one, because the journal holds only one run at a time.
     */
    private fun offerRecovery() {
        val journal = RunJournal(filesDir)
        if (!journal.hasPending()) return
        val info = journal.pendingInfo()
        AlertDialog.Builder(this)
            .setTitle("Unfinished run")
            .setMessage(
                (if (info.isBlank()) "A previous run did not finish." else info) +
                    "\n\nThe app stopped before the run was saved. Keep what was recorded?",
            )
            .setPositiveButton("Save it") { _, _ ->
                startService(
                    Intent(this, RecordService::class.java)
                        .setAction(RecordService.ACTION_RECOVER),
                )
            }
            .setNegativeButton("Discard") { _, _ -> journal.finish() }
            .setCancelable(false)
            .show()
    }

    override fun onResume() {
        super.onResume()
        RunmaxBus.listener = { hud -> runOnUiThread { render(hud) } }
        render(RunmaxBus.hud)
    }

    override fun onPause() {
        RunmaxBus.listener = null
        super.onPause()
    }

    private fun buildUi(): View {
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(BG)
            setPadding(dp(20), dp(28), dp(20), dp(20))
        }

        statusView = TextView(this).apply {
            setTextColor(MUTED)
            textSize = 13f
            letterSpacing = 0.12f
            text = "RUNMAX · READY"
        }
        root.addView(statusView)

        timeView = TextView(this).apply {
            setTextColor(MUTED)
            textSize = 20f
            typeface = Typeface.MONOSPACE
            text = "0:00"
        }
        root.addView(timeView)

        paceView = TextView(this).apply {
            setTextColor(FG)
            textSize = 76f
            typeface = Typeface.create(Typeface.MONOSPACE, Typeface.BOLD)
            includeFontPadding = false
            text = "--:--"
        }
        root.addView(paceView)

        targetView = TextView(this).apply {
            setTextColor(ACCENT)
            textSize = 16f
            typeface = Typeface.MONOSPACE
            text = ""
        }
        root.addView(targetView)

        coachView = TextView(this).apply {
            setTextColor(FG)
            textSize = 18f
            setPadding(0, dp(14), 0, dp(14))
            text = "Set your threshold pace, then press start."
        }
        root.addView(coachView)

        distView = TextView(this).apply {
            setTextColor(FG)
            textSize = 34f
            typeface = Typeface.MONOSPACE
            text = "0.00 km"
        }
        root.addView(distView)

        gridView = TextView(this).apply {
            setTextColor(MUTED)
            textSize = 15f
            typeface = Typeface.MONOSPACE
            setLineSpacing(dp(4).toFloat(), 1f)
            text = ""
        }
        root.addView(gridView)

        val spacer = View(this)
        root.addView(spacer, LinearLayout.LayoutParams(1, 0, 1f))

        val buttons = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER
        }
        primaryButton = Button(this).apply {
            text = "START"
            textSize = 16f
            setOnClickListener { toggleRecording() }
        }
        stopButton = Button(this).apply {
            text = "STOP"
            textSize = 16f
            isEnabled = false
            setOnClickListener { send(RecordService.ACTION_STOP) }
        }
        buttons.addView(primaryButton, weight())
        buttons.addView(stopButton, weight())
        root.addView(buttons)

        // A second row keeps every button readable on a small, old phone.
        val nav = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER
        }
        val logButton = Button(this).apply {
            text = "LOG"
            textSize = 14f
            setOnClickListener { showTrainingLog() }
        }
        val insightsButton = Button(this).apply {
            text = "FITNESS"
            textSize = 14f
            setOnClickListener { showInsights() }
        }
        val settingsButton = Button(this).apply {
            text = "SETTINGS"
            textSize = 14f
            setOnClickListener { showSettings() }
        }
        nav.addView(logButton, weight())
        nav.addView(insightsButton, weight())
        nav.addView(settingsButton, weight())
        root.addView(nav)
        return ScrollView(this).apply { addView(root) }
    }

    private fun weight(): LinearLayout.LayoutParams =
        LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            .apply { setMargins(dp(4), 0, dp(4), 0) }

    private fun toggleRecording() {
        when {
            !running -> {
                Prefs.save(this, Prefs.load(this))
                send(RecordService.ACTION_START)
                running = true
                primaryButton.text = "PAUSE"
                stopButton.isEnabled = true
                statusView.text = "RUNMAX · RECORDING"
            }
            !paused -> {
                send(RecordService.ACTION_PAUSE)
                paused = true
                primaryButton.text = "RESUME"
                statusView.text = "RUNMAX · PAUSED"
            }
            else -> {
                send(RecordService.ACTION_RESUME)
                paused = false
                primaryButton.text = "PAUSE"
                statusView.text = "RUNMAX · RECORDING"
            }
        }
    }

    private fun send(action: String) {
        val i = Intent(this, RecordService::class.java).setAction(action)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            startForegroundService(i)
        } else {
            startService(i)
        }
    }

    private fun render(hud: Hud) {
        if (hud.isEmpty()) return
        running = hud["running"] == "1"
        paused = hud["paused"] == "1"
        if (!running && RunmaxBus.summary.isNotEmpty()) {
            val s = RunmaxBus.summary
            statusView.text = "RUNMAX · SAVED"
            val ex = RunmaxBus.extras
            val sport = ex["sport"] ?: "Run"
            val distText = ex["dstr"]
                ?: String.format(Locale.US, "%.2f km", (s["dist"]?.toDoubleOrNull() ?: 0.0) / 1000.0)
            val avgText = ex["astr"]?.takeIf { it.isNotBlank() && !it.startsWith("--") }
                ?: pace(s["pace"]?.toDoubleOrNull() ?: 0.0)
            coachView.text = buildString {
                if (sport != "Run") append(sport).append(" · ")
                append(distText).append(" in ").append(clock(s["time"]?.toDoubleOrNull() ?: 0.0))
                append(" · avg ").append(avgText)
                append(" · ").append(s["cal"]?.toDoubleOrNull()?.toInt() ?: 0).append(" kcal")
                val gstr = ex["gstr"].orEmpty()
                if (gstr.isNotEmpty() && !gstr.startsWith("--")) {
                    append(" · GAP ").append(gstr)
                }
            }
            primaryButton.text = "START"
            stopButton.isEnabled = false
            val decoup = s["decoup"]?.toDoubleOrNull() ?: 0.0
            val fade = s["fade"]?.toDoubleOrNull() ?: 0.0
            val cad = s["cad"]?.toDoubleOrNull() ?: 0.0
            gridView.text = buildString {
                // Best efforts and estimated power, all from the phone alone.
                val best = listOf(
                    "1_km" to "1 km",
                    "1_mile" to "1 mi",
                    "5_km" to "5 km",
                    "10_km" to "10 km",
                )
                val bestLines = best.mapNotNull { (k, label) ->
                    ex[k]?.toDoubleOrNull()?.let { label to it }
                }
                if (bestLines.isNotEmpty()) {
                    append("BEST  ")
                    append(bestLines.joinToString("  ") { "${it.first} ${clock(it.second)}" })
                    append("\n")
                }
                if ((ex["ftp"]?.toDoubleOrNull() ?: 0.0) > 0.0) {
                    append(String.format(Locale.US, "POWER  FTP ~%.0f W (est)\n", ex["ftp"]!!.toDouble()))
                }
                val prs = RunmaxBus.prDeltas
                if (prs.isNotEmpty()) {
                    append("PR  ")
                    append(prs.entries.joinToString("  ") { (k, v) -> "$k -${v.toInt()} s" })
                    append("\n")
                }
                val wSteps = ex["wsteps"]?.toIntOrNull() ?: 0
                if (wSteps > 0) {
                    append("WORKOUT  ${ex["wontarget"]}/${ex["wsteps"]} on target")
                    append(" (${ex["wpct"]}%)\n")
                }
                val spl = ex["splits"].orEmpty()
                if (spl.isNotEmpty()) {
                    append("SPLITS  ")
                    append(spl.split('_').joinToString("  ") { part ->
                        clock(part.substringAfter('-').toDoubleOrNull() ?: 0.0)
                    })
                    append("\n")
                }
                if (cad > 0) append(String.format(Locale.US, "CAD  %.0f spm\n", cad))
                if (decoup > 0) {
                    append(
                        String.format(
                            Locale.US,
                            "DECOUPLING %.1f%% %s\n",
                            decoup,
                            if (decoup > 5.0) "(high)" else "(good)",
                        ),
                    )
                } else if (fade > 0) {
                    // No strap: the honest stand-in is pace fade.
                    append(String.format(Locale.US, "PACE FADE %.1f%%\n", fade))
                }
            }
            return
        }
        primaryButton.text = if (paused) "RESUME" else if (running) "PAUSE" else "START"
        statusView.text = when {
            paused -> "RUNMAX · PAUSED"
            running -> "RUNMAX · RECORDING"
            else -> "RUNMAX · READY"
        }

        val paceSec = hud["pace"]?.toDoubleOrNull() ?: 0.0
        val target = hud["target"]?.toDoubleOrNull() ?: 0.0
        val delta = hud["delta"]?.toDoubleOrNull() ?: 0.0
        val pstr = hud["pstr"].orEmpty()
        // Pace only makes sense for pace sports; a ride shows km/h instead.
        val isPaceSport = pstr.contains("/km") || pstr.contains("/mi")
        timeView.text = clock(hud["elapsed"]?.toDoubleOrNull() ?: 0.0)
        paceView.text = pstr.ifEmpty { if (paceSec > 0) pace(paceSec) else "--:--" }
        distView.text = hud["dstr"] ?: String.format(
            Locale.US, "%.2f km", (hud["dist"]?.toDoubleOrNull() ?: 0.0) / 1000.0,
        )

        if (target > 0 && isPaceSport) {
            val sign = if (delta > 0) "-" else "+"
            targetView.text = "TARGET ${pace(target)}   ${sign}${Math.abs(delta).toInt()} s/km"
            targetView.setTextColor(if (Math.abs(delta) <= 8) GOOD else ACCENT)
        } else {
            targetView.text = "FREE"
            targetView.setTextColor(MUTED)
        }

        coachView.text = hud["coach"].orEmpty().ifEmpty {
            hud["step"].orEmpty()
        }

        val avg = hud["avg"]?.toDoubleOrNull() ?: 0.0
        val gap = hud["gap"]?.toDoubleOrNull() ?: 0.0
        val hr = hud["hr"]?.toDoubleOrNull() ?: 0.0
        val hrZone = hud["hrzone"] ?: "0"
        val cad = hud["cad"]?.toDoubleOrNull() ?: 0.0
        val cadEst = hud["cadest"] == "1"
        val hrEst = hud["hrest"] == "1"
        val grade = hud["grade"]?.toDoubleOrNull() ?: 0.0
        val zoneLabel = hud["zlabel"].orEmpty()
        val sched = hud["sd"]?.toDoubleOrNull() ?: 0.0
        val need = hud["reqpace"]?.toDoubleOrNull() ?: 0.0
        val astr = hud["astr"].orEmpty()
        val gstr = hud["gstr"].orEmpty()
        gridView.text = buildString {
            append("AVG  ${astr.ifEmpty { pace(avg) }}")
            if (gstr.isNotEmpty() && !gstr.startsWith("--")) append("    GAP  $gstr")
            append("\n")
            append("HR   ${hr.toInt()}${if (hrEst) " est" else ""} bpm  Z$hrZone")
            append("   CAD ${cad.toInt()}${if (cadEst) " est" else ""}\n")
            append(String.format(Locale.US, "GRADE %+.1f%%", grade * 100))
            if (zoneLabel.isNotEmpty()) append("\nZONE $zoneLabel")
            if (sched != 0.0) {
                val sign = if (sched > 0) "+" else "\u2212"
                append(String.format(Locale.US, "\nSCHEDULE %s%.0f s", sign, Math.abs(sched)))
                if (need > 0 && need < 900) append("   NEED ${pace(need)}")
            }
        }
    }

    private fun clock(sec: Double): String {
        val s = sec.toInt()
        return if (s >= 3600) {
            String.format(Locale.US, "%d:%02d:%02d", s / 3600, (s % 3600) / 60, s % 60)
        } else {
            String.format(Locale.US, "%d:%02d", s / 60, s % 60)
        }
    }

    private fun pace(sec: Double): String {
        if (sec <= 0 || !sec.isFinite()) return "--:--"
        val s = sec.toInt()
        return String.format(Locale.US, "%d:%02d", s / 60, s % 60)
    }

    private fun showSettings() {
        val cfg = Prefs.load(this)
        val box = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(20), dp(8), dp(20), dp(8))
        }
        val sport = field(
            box,
            "Sport (Run, TrailRun, Ride, Swim, Hike, Rowing, WeightTraining, Yoga…)",
            cfg.sport,
        )
        val units = field(box, "Units: km or mi", if (cfg.imperial) "mi" else "km")
        val maxHr = field(box, "Max heart rate", cfg.maxHr.toString())
        val restHr = field(box, "Resting heart rate", cfg.restHr.toString())
        val threshold = field(box, "Threshold pace (mm:ss)", formatPace(cfg.thresholdPace))
        val target = field(box, "Target pace (mm:ss)", formatPace(cfg.targetPace))
        val weight = field(box, "Weight kg", cfg.weight.toString())
        val cadence = field(box, "Target cadence", cfg.cadence.toString())
        val goalKm = field(box, "Goal distance km (0 = none)", (cfg.goalMeters / 1000).toString())
        val weekGoalKm = field(
            box,
            "Weekly distance goal km (0 = none, shown in the training log)",
            (cfg.weekGoalMeters / 1000.0).toString(),
        )
        val zones = field(box, "HR zones: nor5 / hr7 / lthr", cfg.preset)
        val mode = field(box, "Mode: pace / hr / free", cfg.mode)
        val verbosity = field(box, "Coach: 0 minimal, 1 standard, 2 coach, 3 chatty", cfg.verbosity.toString())
        val workout = field(
            box,
            "Workout: none / easy / long / tempo / threshold / intervals / norwegian / 30_30 / cruise / hills / fartlek / strides",
            cfg.workout,
        )
        val intensity = field(box, "Hold intensity zone 1-6 (0 = off)", cfg.intensity.toString())
        val adaptive = field(box, "Adaptive pacing 1/0 (pace from D' and fade)", if (cfg.adaptive) "1" else "0")
        val deltaCues = field(box, "Delta callouts 1/0 (every 2 min)", if (cfg.deltaCues) "1" else "0")

        // Strap picker: scans for real BLE devices, because a strap does not
        // have to be bonded in Android settings to work, and most users never
        // open that screen. Bonded/paired devices are listed first, without
        // waiting for the scan. "No strap" is a normal choice: the engine then
        // estimates HR and cadence from speed and grade.
        var hrAddress = cfg.hrSource
        val hrButton = Button(this)
        hrButton.text = hrLabel(hrAddress)
        hrButton.setOnClickListener {
            val scanner = BleHr(this, {}, { msg -> android.util.Log.i("RunmaxScan", msg) })
            val names = ArrayList<String>()
            val addrs = ArrayList<String>()
            val seen = HashSet<String>()
            for (d in scanner.bondedDevices()) {
                if (seen.add(d.address)) {
                    // d.name needs BLUETOOTH_CONNECT on Android 12+; a denied
                    // permission must show a plain label, not crash the dialog.
                    names.add("${scanner.label(d)} — paired")
                    addrs.add(d.address)
                }
            }
            val adapter = android.widget.ArrayAdapter(
                this,
                android.R.layout.simple_list_item_1,
                names,
            )
            val list = android.widget.ListView(this).apply { this.adapter = adapter }
            val status = TextView(this).apply {
                text = "Scanning for nearby straps…"
                setTextColor(MUTED)
                textSize = 13f
                setPadding(dp(24), dp(10), dp(24), dp(10))
            }
            val none = Button(this).apply {
                text = "Use no strap (estimate HR)"
                textSize = 14f
            }
            val column = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                addView(status)
                addView(list, LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f,
                ))
                addView(none)
            }
            val dialog = AlertDialog.Builder(this)
                .setTitle("Heart-rate strap")
                .setView(column)
                .setNegativeButton("Cancel", null)
                .create()
            list.setOnItemClickListener { _, _, which, _ ->
                hrAddress = addrs[which]
                hrButton.text = hrLabel(hrAddress)
                scanner.stopScan()
                dialog.dismiss()
            }
            none.setOnClickListener {
                hrAddress = ""
                hrButton.text = hrLabel(hrAddress)
                scanner.stopScan()
                dialog.dismiss()
            }
            dialog.setOnDismissListener { scanner.stopScan() }
            dialog.show()
            scanner.startScan { name, address, isHr ->
                if (!seen.add(address)) return@startScan
                runOnUiThread {
                    names.add(if (isHr) "$name  ❤  strap" else name)
                    addrs.add(address)
                    adapter.notifyDataSetChanged()
                    status.text = "${names.size} found · tap one to use"
                }
            }
        }
        box.addView(hrButton)

        AlertDialog.Builder(this)
            .setTitle("Athlete setup")
            .setView(ScrollView(this).apply { addView(box) })
            .setPositiveButton("Save") { _, _ ->
                Prefs.save(
                    this,
                    cfg.copy(
                        maxHr = maxHr.text.toString().toIntOrNull() ?: cfg.maxHr,
                        restHr = restHr.text.toString().toIntOrNull() ?: cfg.restHr,
                        thresholdPace = parsePace(threshold.text.toString(), cfg.thresholdPace),
                        targetPace = parsePace(target.text.toString(), cfg.targetPace),
                        weight = weight.text.toString().toDoubleOrNull() ?: cfg.weight,
                        cadence = cadence.text.toString().toIntOrNull() ?: cfg.cadence,
                        goalMeters = (goalKm.text.toString().toDoubleOrNull() ?: 0.0).toInt() * 1000,
                        weekGoalMeters =
                            ((weekGoalKm.text.toString().toDoubleOrNull() ?: 0.0) * 1000).toInt(),
                        preset = zones.text.toString().trim().ifEmpty { cfg.preset },
                        mode = mode.text.toString().trim().ifEmpty { cfg.mode },
                        verbosity = verbosity.text.toString().toIntOrNull() ?: cfg.verbosity,
                        workout = workout.text.toString().trim().let { if (it == "none") "" else it },
                        intensity = (intensity.text.toString().toIntOrNull() ?: 0).coerceIn(0, 6),
                        adaptive = adaptive.text.toString().trim() != "0",
                        deltaCues = deltaCues.text.toString().trim() != "0",
                        hrSource = hrAddress,
                        sport = sport.text.toString().trim().ifEmpty { cfg.sport },
                        imperial = units.text.toString().trim()
                            .lowercase(Locale.US).startsWith("mi"),
                    ),
                )
            }
            .setNegativeButton("Cancel", null)
            .show()
    }

    /**
     * Training paces and fitness trend, computed by Rust and only placed here.
     *
     * Works with zero extra devices: threshold pace gives VDOT, and the saved
     * run history gives CTL/ATL/ramp. A race result can override the estimate.
     */
    private fun showInsights() {
        val cfg = Prefs.load(this)
        val engine = ai.runmax.core.Engine()
        val box = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(22), dp(10), dp(22), dp(10))
        }
        fun section(title: String) {
            box.addView(TextView(this).apply {
                text = title
                setTextColor(ACCENT)
                textSize = 13f
                letterSpacing = 0.1f
                setPadding(0, dp(16), 0, dp(4))
            })
        }
        fun body(text: String): TextView = TextView(this).apply {
            this.text = text
            setTextColor(FG)
            textSize = 15f
            typeface = Typeface.MONOSPACE
            setLineSpacing(dp(4).toFloat(), 1f)
        }
        fun recordOf(out: String, prefix: String): Map<String, String> {
            val line = out.lineSequence().firstOrNull { it.startsWith(prefix) } ?: return emptyMap()
            val map = HashMap<String, String>()
            for (part in line.substringAfter('|').split(';')) {
                val i = part.indexOf('=')
                if (i > 0) map[part.substring(0, i)] = part.substring(i + 1)
            }
            return map
        }
        fun band(p: String?): String {
            val slow = p?.substringAfter('-')?.toDoubleOrNull() ?: return "--:--"
            val fast = p?.substringBefore('-')?.toDoubleOrNull() ?: return "--:--"
            return "${pace(fast)}-${pace(slow)}"
        }

        section("TRAINING PACES (VDOT)")
        val pacesView = body("")
        box.addView(pacesView)
        fun renderPaces(out: String) {
            val p = recordOf(out, "paces|")
            val vdot = p["vdot"]?.toDoubleOrNull() ?: 0.0
            val labels = listOf(
                "E easy" to "easy",
                "M marathon" to "marathon",
                "T threshold" to "threshold",
                "I interval" to "interval",
                "R repetition" to "repetition",
            )
            pacesView.text = buildString {
                append(String.format(Locale.US, "VDOT %.1f /km bands\n", vdot))
                for ((label, key) in labels) {
                    append(String.format(Locale.US, "%-12s %s\n", label, band(p[key])))
                }
            }
        }
        renderPaces(engine.raw("paces pace:${cfg.thresholdPace}"))
        box.addView(TextView(this).apply {
            text = "From your threshold pace. Enter a real race for a sharper number."
            setTextColor(MUTED)
            textSize = 12f
            setPadding(0, dp(4), 0, 0)
        })
        val raceKm = field(box, "Race distance km", "5")
        val raceTime = field(box, "Race time mm:ss", "20:00")
        val useRace = Button(this).apply {
            text = "Use race result"
            textSize = 14f
            setOnClickListener {
                val km = raceKm.text.toString().toDoubleOrNull() ?: 0.0
                val sec = parsePace(raceTime.text.toString(), 0)
                if (km > 0.0 && sec > 0) {
                    renderPaces(engine.raw("paces dist:${(km * 1000).toInt()} time:$sec"))
                }
            }
        }
        box.addView(useRace)

        section("FITNESS TREND (saved runs)")
        val loads = Prefs.dailyLoads(this, 28)
        val fit = recordOf(
            engine.raw("report hist:" + loads.joinToString(",") { it.toInt().toString() }),
            "fitness|",
        )
        val ctl = fit["ctl"]?.toDoubleOrNull() ?: 0.0
        val atl = fit["atl"]?.toDoubleOrNull() ?: 0.0
        val ramp = fit["ramp"]?.toDoubleOrNull() ?: 0.0
        val acwr = fit["acwr"]?.toDoubleOrNull() ?: 0.0
        val fitnessView = body(
            if (ctl <= 0.0) {
                "No saved runs yet.\nFinish a run and it appears here."
            } else {
                String.format(
                    Locale.US,
                    "CTL fitness   %.1f\nATL fatigue   %.1f\nRamp          %+.1f /week\nACWR          %.2f%s",
                    ctl,
                    atl,
                    ramp,
                    acwr,
                    if (ramp > 8.0) "\nBack off: ramp is high." else "",
                )
            },
        )
        box.addView(fitnessView)

        section("SEGMENTS (your own routes)")
        val segView = body("")
        fun renderSegments() {
            val segs = Prefs.segments(this)
            segView.text = if (segs.isEmpty()) {
                "No saved route yet.\nFinish a run, then press the button below."
            } else {
                segs.joinToString("\n") { s ->
                    "%-14s %s".format(
                        Locale.US,
                        s.name,
                        if (s.bestSeconds > 0.0) clock(s.bestSeconds) else "--:--",
                    )
                }
            }
        }
        renderSegments()
        box.addView(segView)
        box.addView(Button(this).apply {
            text = "Save last route as a segment"
            textSize = 14f
            setOnClickListener {
                val last = Prefs.lastRoute(this@MainActivity)
                if (last == null) {
                    segView.text = "No finished run yet. Finish one first."
                } else {
                    val name = "Route " + (Prefs.segments(this@MainActivity).size + 1)
                    Prefs.addSegment(this@MainActivity, name, last.second)
                    renderSegments()
                }
            }
        })
        if (RunmaxBus.segmentLines.isNotEmpty()) {
            box.addView(body("\nLast run:\n" + RunmaxBus.segmentLines.joinToString("\n")))
        }
        box.addView(TextView(this).apply {
            text = "Matched from your GPS track. Times are your own, no leaderboard."
            setTextColor(MUTED)
            textSize = 12f
            setPadding(0, dp(4), 0, 0)
        })

        section("LAST RUN: BEST EFFORTS")
        val ex = RunmaxBus.extras
        val efforts = listOf(
            "1_km" to "1 km",
            "1_mile" to "1 mile",
            "5_km" to "5 km",
            "10_km" to "10 km",
        ).mapNotNull { (k, label) ->
            ex[k]?.toDoubleOrNull()?.let { Triple(k, label, it) }
        }
        val prs = RunmaxBus.prDeltas
        box.addView(body(
            if (efforts.isEmpty()) {
                "No finished run in this session. Finish one and its best efforts appear here."
            } else {
                efforts.joinToString("\n") { (key, label, sec) ->
                    val delta = prs[key]
                    String.format(
                        Locale.US,
                        "%-8s %s%s",
                        label,
                        clock(sec),
                        if (delta != null) "   PR -${delta.toInt()} s" else "",
                    )
                }
            },
        ))
        val ftp = ex["ftp"]?.toDoubleOrNull() ?: 0.0
        if (ftp > 0.0) {
            section("POWER (estimated from speed and grade)")
            box.addView(body(String.format(Locale.US, "FTP ~%.0f W\nPeak ~%.0f W", ftp, ex["peak"]?.toDoubleOrNull() ?: 0.0)))
            box.addView(TextView(this).apply {
                text = "A model, not a meter. Use a power meter for measured watts."
                setTextColor(MUTED)
                textSize = 12f
            })
        }

        section("LAST RUN")
        val s = RunmaxBus.summary
        val decoup = s["decoup"]?.toDoubleOrNull() ?: 0.0
        val fade = s["fade"]?.toDoubleOrNull() ?: 0.0
        box.addView(body(
            when {
                decoup > 0 -> String.format(
                    Locale.US,
                    "Decoupling %.1f%% %s",
                    decoup,
                    if (decoup > 5.0) "- above the 5% line" else "- well coupled",
                )
                fade > 0 -> String.format(
                    Locale.US,
                    "Pace fade %.1f%% (no strap: decoupling needs HR)",
                    fade,
                )
                else -> "No finished run in this session."
            },
        ))

        AlertDialog.Builder(this)
            .setTitle("Fitness")
            .setView(ScrollView(this).apply { addView(box) })
            .setPositiveButton("Close", null)
            .setOnDismissListener { engine.close() }
            .show()
    }

    /**
     * Week / month / year / all-time recap from the saved run records, plus the
     * personal records and the recent runs. Rust computes every number; this
     * method formats and places it. No account and no upload.
     */
    private fun showTrainingLog() {
        val engine = ai.runmax.core.Engine()
        val cfg = Prefs.load(this)
        val box = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(18), dp(8), dp(18), dp(8))
        }
        val content = TextView(this).apply {
            setTextColor(FG)
            textSize = 13f
            typeface = Typeface.MONOSPACE
            setLineSpacing(dp(4).toFloat(), 1f)
        }
        var period = "week"
        fun render() {
            val out = engine.raw(
                "recap period:$period ref:${System.currentTimeMillis() / 86_400_000L} " +
                    "runs:${Prefs.runRecordsParam(this)}",
            )
            content.text = formatRecap(out, period, cfg)
        }
        val tabs = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        for ((key, label) in listOf(
            "week" to "WEEK",
            "month" to "MONTH",
            "year" to "YEAR",
            "all" to "ALL",
        )) {
            tabs.addView(Button(this).apply {
                text = label
                textSize = 12f
                setOnClickListener {
                    period = key
                    render()
                }
            }, weight())
        }
        box.addView(tabs)
        box.addView(content)
        box.addView(TextView(this).apply {
            text = "Stored on this phone only. No account, no upload."
            setTextColor(MUTED)
            textSize = 11f
            setPadding(0, dp(8), 0, 0)
        })
        render()

        AlertDialog.Builder(this)
            .setTitle("Training log")
            .setView(ScrollView(this).apply { addView(box) })
            .setPositiveButton("Close", null)
            .setOnDismissListener { engine.close() }
            .show()
    }

    private fun formatRecap(out: String, period: String, cfg: RunConfig): String {
        val lines = out.lineSequence().filter { it.isNotEmpty() }.toList()
        val r = fieldsOf(lines.firstOrNull { it.startsWith("recap|") } ?: "")
        if (r.isEmpty()) return "The engine could not read the run history."

        fun distText(m: Double): String = if (cfg.imperial) {
            String.format(Locale.US, "%.1f mi", m / 1609.344)
        } else {
            String.format(Locale.US, "%.1f km", m / 1000.0)
        }
        fun barDist(line: String): Double =
            line.substringAfter('|').split(';').getOrNull(1)?.toDoubleOrNull() ?: 0.0

        val dist = r["dist"]?.toDoubleOrNull() ?: 0.0
        val timeS = r["time"]?.toDoubleOrNull() ?: 0.0
        val elev = r["elev"]?.toDoubleOrNull() ?: 0.0
        val cal = r["cal"]?.toDoubleOrNull() ?: 0.0
        val effort = r["effort"]?.toDoubleOrNull() ?: 0.0
        val paceS = r["pace"]?.toDoubleOrNull() ?: 0.0
        val active = r["active"]?.toIntOrNull() ?: 0
        val runs = r["runs"]?.toIntOrNull() ?: 0
        val prevDist = r["prev_dist"]?.toDoubleOrNull() ?: 0.0
        val prevTime = r["prev_time"]?.toDoubleOrNull() ?: 0.0
        val streak = r["streak"]?.toIntOrNull() ?: 0
        val bestWeek = r["best_week"]?.toDoubleOrNull() ?: 0.0
        val longest = r["longest"]?.toDoubleOrNull() ?: 0.0

        val sb = StringBuilder()
        sb.append(r["label"] ?: period).append("\n")
        sb.append("_".repeat(30)).append("\n")
        sb.append("Distance  ").append(distText(dist)).append("\n")
        sb.append("Time      ").append(clock(timeS)).append("\n")
        sb.append("Runs      ").append(runs)
        sb.append("   Active ").append(active).append(" day(s)\n")
        if (elev > 0) sb.append(String.format(Locale.US, "Elevation %.0f m\n", elev))
        if (cal > 0) sb.append(String.format(Locale.US, "Calories  %.0f\n", cal))
        if (effort > 0) sb.append(String.format(Locale.US, "Effort    %.0f\n", effort))
        if (paceS > 0) {
            val shown = if (cfg.imperial) paceS * 1.609344 else paceS
            sb.append("Avg pace  ").append(pace(shown))
                .append(if (cfg.imperial) " /mi\n" else " /km\n")
        }
        if (longest > 0.0) {
            sb.append("Longest   ").append(distText(longest))
                .append(" (").append(r["longest_sport"] ?: "Run").append(")\n")
        }
        if (streak > 0) sb.append("Streak    ").append(streak).append(" day(s)\n")
        if (bestWeek > 0.0) sb.append("Best week ").append(distText(bestWeek)).append("\n")

        if (period != "all" && dist > 0.0) {
            sb.append("vs last   ")
            if (prevDist > 0.0) {
                sb.append(String.format(Locale.US, "%+.0f%% distance", (dist - prevDist) / prevDist * 100.0))
                if (prevTime > 0.0) {
                    sb.append(String.format(Locale.US, "   %+.0f%% time", (timeS - prevTime) / prevTime * 100.0))
                }
            } else {
                sb.append("no run in the period before")
            }
            sb.append("\n")
        }
        if (period == "week" && cfg.weekGoalMeters > 0) {
            sb.append(String.format(
                Locale.US,
                "Goal %.1f km: %.0f%%\n",
                cfg.weekGoalMeters / 1000.0,
                dist / cfg.weekGoalMeters * 100.0,
            ))
        }

        val bars = lines.filter { it.startsWith("bar|") }
        if (bars.isNotEmpty()) {
            sb.append("\n").append(
                when (period) {
                    "week" -> "BY DAY\n"
                    "month" -> "BY WEEK\n"
                    else -> "BY MONTH\n"
                },
            )
            val max = bars.maxOfOrNull { barDist(it) } ?: 0.0
            for (line in bars) {
                val label = line.substringAfter('|').substringBefore(';')
                val d = barDist(line)
                if (d <= 0.0) {
                    sb.append(String.format(Locale.US, "%-5s .\n", label))
                    continue
                }
                val n = if (max > 0.0) ((d / max) * 12.0).toInt().coerceIn(1, 12) else 1
                sb.append(String.format(Locale.US, "%-5s %-12s %s\n", label, "#".repeat(n), distText(d)))
            }
        }

        val sports = lines.filter { it.startsWith("sport|") }
        if (sports.isNotEmpty()) {
            sb.append("\nBY SPORT\n")
            for (line in sports) {
                val f = line.substringAfter('|').split(';')
                val sport = f.getOrNull(0) ?: "Run"
                val d = f.getOrNull(1)?.toDoubleOrNull() ?: 0.0
                val t = f.getOrNull(2)?.toDoubleOrNull() ?: 0.0
                val n = f.getOrNull(3)?.toIntOrNull() ?: 0
                sb.append(String.format(Locale.US, "%-6s %s  %s  (%d)\n", sport, distText(d), clock(t), n))
            }
        }

        val prs = Prefs.personalRecords(this).entries.sortedBy { it.key }
        if (prs.isNotEmpty()) {
            sb.append("\nPERSONAL RECORDS\n")
            for ((key, sec) in prs) {
                sb.append(
                    String.format(
                        Locale.US,
                        "%-6s %-7s %s\n",
                        key.substringBefore(':'),
                        key.substringAfter(':').replace('_', ' '),
                        clock(sec),
                    ),
                )
            }
        }

        val recent = Prefs.runRecords(this).takeLast(10).reversed()
        if (recent.isNotEmpty()) {
            sb.append("\nRECENT RUNS\n")
            val df = java.text.SimpleDateFormat("d MMM", Locale.US)
            for (rec in recent) {
                sb.append(
                    String.format(
                        Locale.US,
                        "%-6s %-5s %8s %7s\n",
                        df.format(java.util.Date(rec.day * 86_400_000L)),
                        rec.sport.take(5),
                        distText(rec.distM),
                        clock(rec.timeS),
                    ),
                )
            }
        }
        if (runs == 0) {
            sb.append("\nNo run in this period yet.\nFinish a run and it appears here.")
        }
        return sb.toString()
    }

    /** `recap|a=b;c=d` (or a bare key/value list) to a map. */
    private fun fieldsOf(line: String): Map<String, String> {
        val body = if (line.contains('|')) line.substringAfter('|') else line
        val map = LinkedHashMap<String, String>()
        for (part in body.split(';')) {
            val i = part.indexOf('=')
            if (i > 0) map[part.substring(0, i)] = part.substring(i + 1)
        }
        return map
    }

    private fun field(parent: LinearLayout, label: String, value: String): EditText {
        parent.addView(TextView(this).apply {
            text = label
            setTextColor(MUTED)
            textSize = 13f
            setPadding(0, dp(10), 0, dp(2))
        })
        val e = EditText(this).apply {
            setText(value)
            textSize = 16f
            inputType = InputType.TYPE_CLASS_TEXT
        }
        parent.addView(e)
        return e
    }

    private fun requestPermissionsIfNeeded() {
        val needed = mutableListOf<String>()
        if (checkSelfPermission(Manifest.permission.ACCESS_FINE_LOCATION) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            needed.add(Manifest.permission.ACCESS_FINE_LOCATION)
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q &&
            checkSelfPermission(Manifest.permission.ACTIVITY_RECOGNITION) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            needed.add(Manifest.permission.ACTIVITY_RECOGNITION)
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            needed.add(Manifest.permission.POST_NOTIFICATIONS)
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S &&
            checkSelfPermission(Manifest.permission.BLUETOOTH_CONNECT) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            needed.add(Manifest.permission.BLUETOOTH_CONNECT)
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S &&
            checkSelfPermission(Manifest.permission.BLUETOOTH_SCAN) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            needed.add(Manifest.permission.BLUETOOTH_SCAN)
        }
        if (needed.isNotEmpty()) {
            requestPermissions(needed.toTypedArray(), 1)
        }
    }

    private fun hrLabel(address: String): String =
        if (address.isBlank()) {
            "Heart-rate strap: none (estimated)"
        } else {
            "Heart-rate strap: ${address.takeLast(8)}"
        }

    private fun dp(v: Int): Int = (v * resources.displayMetrics.density).toInt()

    private companion object {
        const val BG = 0xFF0B0F14.toInt()
        const val FG = 0xFFF2F5F7.toInt()
        const val MUTED = 0xFF8FA0AE.toInt()
        const val ACCENT = 0xFFFF6B35.toInt()
        const val GOOD = 0xFF38D39F.toInt()
    }
}
