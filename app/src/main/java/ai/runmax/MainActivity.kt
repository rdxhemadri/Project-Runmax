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
        requestPermissionsIfNeeded()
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
        val settingsButton = Button(this).apply {
            text = "SETTINGS"
            textSize = 16f
            setOnClickListener { showSettings() }
        }
        buttons.addView(primaryButton, weight())
        buttons.addView(stopButton, weight())
        buttons.addView(settingsButton, weight())
        root.addView(buttons)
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
            coachView.text = String.format(
                Locale.US,
                "%.2f km in %s · avg %s /km · %s kcal",
                (s["dist"]?.toDoubleOrNull() ?: 0.0) / 1000.0,
                clock(s["time"]?.toDoubleOrNull() ?: 0.0),
                pace(s["pace"]?.toDoubleOrNull() ?: 0.0),
                s["cal"]?.toDoubleOrNull()?.toInt() ?: 0,
            )
            primaryButton.text = "START"
            stopButton.isEnabled = false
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
        timeView.text = clock(hud["elapsed"]?.toDoubleOrNull() ?: 0.0)
        paceView.text = if (paceSec > 0) pace(paceSec) else "--:--"
        distView.text = String.format(
            Locale.US, "%.2f km", (hud["dist"]?.toDoubleOrNull() ?: 0.0) / 1000.0,
        )

        if (target > 0) {
            val sign = if (delta > 0) "-" else "+"
            targetView.text = "TARGET ${pace(target)}   ${sign}${Math.abs(delta).toInt()} s/km"
            targetView.setTextColor(if (Math.abs(delta) <= 8) GOOD else ACCENT)
        } else {
            targetView.text = "FREE RUN"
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
        val grade = hud["grade"]?.toDoubleOrNull() ?: 0.0
        val zoneLabel = hud["zlabel"].orEmpty()
        val sched = hud["sd"]?.toDoubleOrNull() ?: 0.0
        val need = hud["reqpace"]?.toDoubleOrNull() ?: 0.0
        gridView.text = buildString {
            append("AVG  ${pace(avg)}    GAP  ${pace(gap)}\n")
            append("HR   ${hr.toInt()} bpm  Z$hrZone   CAD ${cad.toInt()}\n")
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
        val maxHr = field(box, "Max heart rate", cfg.maxHr.toString())
        val restHr = field(box, "Resting heart rate", cfg.restHr.toString())
        val threshold = field(box, "Threshold pace (mm:ss)", formatPace(cfg.thresholdPace))
        val target = field(box, "Target pace (mm:ss)", formatPace(cfg.targetPace))
        val weight = field(box, "Weight kg", cfg.weight.toString())
        val cadence = field(box, "Target cadence", cfg.cadence.toString())
        val goalKm = field(box, "Goal distance km (0 = none)", (cfg.goalMeters / 1000).toString())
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

        // Strap picker. Pairing happens in Android Settings; this only chooses
        // among bonded devices, which needs no scan and no location permission.
        var hrAddress = cfg.hrSource
        val hrButton = Button(this)
        hrButton.text = hrLabel(hrAddress)
        hrButton.setOnClickListener {
            val bonded = BleHr(this, {}).bondedDevices()
            if (bonded.isEmpty()) {
                AlertDialog.Builder(this)
                    .setTitle("No paired devices")
                    .setMessage(
                        "Pair the chest strap in Android Settings → Bluetooth first, then pick it here.",
                    )
                    .setPositiveButton("OK", null)
                    .show()
                return@setOnClickListener
            }
            val labels = bonded.map { "${it.name ?: "Unknown"} — ${it.address}" }
            AlertDialog.Builder(this)
                .setTitle("Pick heart-rate strap")
                .setItems((labels + "None").toTypedArray()) { _, which ->
                    hrAddress = if (which >= bonded.size) "" else bonded[which].address
                    hrButton.text = hrLabel(hrAddress)
                }
                .show()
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
                        preset = zones.text.toString().trim().ifEmpty { cfg.preset },
                        mode = mode.text.toString().trim().ifEmpty { cfg.mode },
                        verbosity = verbosity.text.toString().toIntOrNull() ?: cfg.verbosity,
                        workout = workout.text.toString().trim().let { if (it == "none") "" else it },
                        intensity = (intensity.text.toString().toIntOrNull() ?: 0).coerceIn(0, 6),
                        adaptive = adaptive.text.toString().trim() != "0",
                        deltaCues = deltaCues.text.toString().trim() != "0",
                        hrSource = hrAddress,
                    ),
                )
            }
            .setNegativeButton("Cancel", null)
            .show()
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
        if (needed.isNotEmpty()) {
            requestPermissions(needed.toTypedArray(), 1)
        }
    }

    private fun hrLabel(address: String): String =
        if (address.isBlank()) {
            "Heart-rate strap: none"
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
