package ai.runmax

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.location.Location
import android.location.LocationListener
import android.location.LocationManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.util.Log
import ai.runmax.core.Cue
import ai.runmax.core.Engine
import ai.runmax.core.Hud
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/** Shared, process-wide view of the current run for the Activity to observe. */
object RunmaxBus {
    @Volatile var hud: Hud = emptyMap()
    @Volatile var running: Boolean = false
    @Volatile var paused: Boolean = false
    @Volatile var lastCue: String = ""
    @Volatile var summary: Map<String, String> = emptyMap()
    @Volatile var extras: Map<String, String> = emptyMap()
    /** Improvements over stored PRs for the last run, seconds by distance. */
    @Volatile var prDeltas: Map<String, Double> = emptyMap()
    /** Saved-route results for the last run, then shown on the Fitness screen. */
    @Volatile var segmentLines: List<String> = emptyList()

    var listener: ((Hud) -> Unit)? = null

    fun publish(h: Hud) {
        hud = h
        running = h["running"] == "1"
        paused = h["paused"] == "1"
        val text = h["coach"].orEmpty()
        if (text.isNotEmpty()) lastCue = text
        listener?.invoke(h)
    }
}

/**
 * Foreground recording service.
 *
 * Uses the framework `LocationManager` rather than Play Services: no Google
 * dependency, ~0 bytes of extra APK, and it works on Android 7 where Fused
 * Location still needs a Play Services update to exist at all.
 *
 * Power strategy:
 * * 1 Hz / 0 m displacement fixes while recording (minDistance 0 because a
 *   track point is wanted even when stationary, so pace settles to zero).
 * * A partial wake lock only while recording, released on stop, so a locked
 *   phone does not drop the timer.
 * * The coach ticks from the location callback; a 1 s handler tick covers
 *   treadmill and GPS-gap periods without waking anything else.
 */
class RecordService : Service(), LocationListener, SensorEventListener {

    private lateinit var engine: Engine
    private lateinit var speech: Speech
    private lateinit var lm: LocationManager
    private lateinit var sensorManager: SensorManager
    private var stepSensor: Sensor? = null
    private var wakeLock: PowerManager.WakeLock? = null
    private var bleHr: BleHr? = null
    private var ticker: Handler? = null
    private var recording = false
    private var verboseBeepsOnly = false
    private var lastFixMs = 0L
    private var lastProgressMs = 0L
    private var startedIso: String = ""

    /** Rebuilds a run that Android killed; see [RunJournal]. */
    private val journal by lazy { RunJournal(filesDir) }

    override fun onCreate() {
        super.onCreate()
        engine = Engine()
        speech = Speech(this)
        lm = getSystemService(Context.LOCATION_SERVICE) as LocationManager
        sensorManager = getSystemService(Context.SENSOR_SERVICE) as SensorManager
        stepSensor = sensorManager.getDefaultSensor(Sensor.TYPE_STEP_COUNTER)
        // One strap, standard service, no sensor-framework dependency.
        bleHr = BleHr(
            this,
            onBpm = { bpm -> if (recording) logged("hr bpm:$bpm") },
            onStatus = { msg -> Log.i(TAG, "hr: $msg") },
        )
        Log.i(TAG, "engine ${engine.version}")
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_START -> startRun()
            ACTION_PAUSE -> {
                if (recording) publish(logged("pause"))
            }
            ACTION_RESUME -> {
                if (recording) publish(logged("resume"))
            }
            ACTION_RECOVER -> recoverRun()
            ACTION_STOP -> stopRun()
            else -> Unit
        }
        return START_STICKY
    }

    private fun startRun() {
        if (recording) return
        startForeground(NOTIFICATION_ID, buildNotification("Recording", "Starting…"))
        acquireWakeLock()
        val cfg = Prefs.load(this)
        val mode = when (cfg.mode) {
            "hr" -> "hr"
            "free" -> "free"
            else -> "pace"
        }
        val workout = if (cfg.workout.isBlank()) "" else " workout:${cfg.workout}"
        val cmd = buildString {
            append("config maxhr:${cfg.maxHr} resthr:${cfg.restHr} pace:${cfg.thresholdPace}")
            append(" weight:${cfg.weight} sex:${cfg.sex} preset:${cfg.preset}")
            append(" sport:${cfg.sport}")
            append(" imperial:${if (cfg.imperial) 1 else 0} cadence:${cfg.cadence}")
            append("; start t:${System.currentTimeMillis()}")
            if (cfg.goalMeters > 0) append(" goal:${cfg.goalMeters} goalpace:${cfg.goalPace}")
            append(" target:${cfg.targetPace} mode:$mode zone:${cfg.zone}")
            append(" verbosity:${cfg.verbosity}$workout")
            // Intensity zone takes over the pace target when set; adaptive and
            // delta callouts are separate switches so either can be turned off.
            if (cfg.intensity in 1..6) append(" izone:${cfg.intensity}")
            append(" adaptive:${if (cfg.adaptive) 1 else 0}")
            append(" delta:${if (cfg.deltaCues) 1 else 0}")
            // HR simulation is on by default; it is display-only and stops
            // automatically the moment a real strap delivers beats.
            append(" hrest:1")
        }
        journal.begin()
        val reply = logged(cmd)
        startedIso = SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss'Z'", Locale.US).format(Date())
        handleCues(reply.cues)
        publish(reply)
        recording = true
        RunmaxBus.running = true

        startLocationUpdates()
        stepSensor?.let {
            sensorManager.registerListener(this, it, SensorManager.SENSOR_DELAY_NORMAL)
        }
        startTicker()
        if (cfg.hrSource.isNotBlank()) bleHr?.connectAddress(cfg.hrSource)
    }

    /** Run an engine command and record it, so a killed run can be replayed. */
    private fun logged(cmd: String): ai.runmax.core.EngineReply {
        journal.append(cmd)
        return engine.command(cmd)
    }

    /**
     * Finish a run that was interrupted. The journal holds the exact inputs, so
     * the engine rebuilds the distance, time, splits, best efforts and GPX, and
     * the normal save path runs unchanged.
     */
    private fun recoverRun() {
        // A service started with startForegroundService must post its
        // notification within five seconds, even when it stops itself straight
        // away. Android 12+ kills the process otherwise, and the recovery would
        // crash instead of saving the run.
        startForeground(NOTIFICATION_ID, buildNotification("Recovering", "Saving the unfinished run…"))
        if (!journal.hasPending()) {
            stopSelf()
            return
        }
        val lines = journal.replayInto(engine)
        Log.i(TAG, "recovering an interrupted run from $lines journal lines")
        if (lines == 0) {
            journal.finish()
            stopSelf()
            return
        }
        // stopRun() needs the recording flag to reach the save path; it never
        // touches location, sensors or the notification before it checks.
        recording = true
        // The GPX header keeps the real start time from the journal, not now.
        val startMs = journal.lines()
            .firstOrNull { it.contains("start t:") }
            ?.let { Regex("start t:(\\d+)").find(it)?.groupValues?.get(1)?.toLongOrNull() }
        startedIso = SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss'Z'", Locale.US)
            .format(Date(startMs ?: System.currentTimeMillis()))
        stopRun()
    }

    @Suppress("MissingPermission")
    private fun startLocationUpdates() {
        if (checkSelfPermission(Manifest.permission.ACCESS_FINE_LOCATION) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            Log.w(TAG, "no location permission; cannot record")
            return
        }
        try {
            lm.requestLocationUpdates(
                LocationManager.GPS_PROVIDER,
                1000L,
                0f,
                this,
                Looper.getMainLooper(),
            )
            // Network provider helps in the first few seconds before GPS locks.
            lm.requestLocationUpdates(
                LocationManager.NETWORK_PROVIDER,
                2000L,
                0f,
                this,
                Looper.getMainLooper(),
            )
            lm.getLastKnownLocation(LocationManager.GPS_PROVIDER)?.let { onLocationChanged(it) }
        } catch (e: SecurityException) {
            Log.e(TAG, "location denied", e)
        } catch (e: IllegalArgumentException) {
            Log.e(TAG, "provider unavailable", e)
        }
    }

    private fun startTicker() {
        val h = Handler(Looper.getMainLooper())
        ticker = h
        val tick = object : Runnable {
            override fun run() {
                if (!recording) return
                val now = System.currentTimeMillis()
                // Only tick when GPS has gone quiet; otherwise the fix path
                // already drives the coach.
                if (now - lastFixMs > 1500) {
                    publish(engine.command("tick t:$now"))
                }
                h.postDelayed(this, 1000)
            }
        }
        h.postDelayed(tick, 1000)
    }

    override fun onLocationChanged(location: Location) {
        if (!recording) return
        lastFixMs = System.currentTimeMillis()
        val acc = if (location.hasAccuracy()) location.accuracy.toDouble() else 20.0
        val speed = if (location.hasSpeed()) location.speed.toDouble() else Double.NaN
        val alt = if (location.hasAltitude()) location.altitude else Double.NaN
        val cmd = buildString {
            append("fix t:${location.time} lat:${location.latitude} lon:${location.longitude}")
            append(" alt:$alt speed:$speed acc:$acc")
        }
        publish(logged(cmd))
        updateNotification()

        // A one-line snapshot for the recovery dialog, ten times a minute: cheap
        // enough for flash, and it makes the prompt mean something.
        val now = System.currentTimeMillis()
        if (now - lastProgressMs > 10_000) {
            lastProgressMs = now
            val hud = RunmaxBus.hud
            val km = ((hud["dist"]?.toDoubleOrNull() ?: 0.0) / 1000.0).coerceAtLeast(0.0)
            // Before the first fix the engine reports elapsed -1; a snapshot that
            // reads "0:-1" is worse than no snapshot at all.
            val sec = (hud["elapsed"]?.toDoubleOrNull() ?: 0.0).coerceAtLeast(0.0)
            journal.appendProgress(
                String.format(
                    Locale.US,
                    "%.2f km · %d:%02d · %s",
                    km,
                    (sec / 60).toInt(),
                    (sec % 60).toInt(),
                    startedIso,
                ),
            )
        }
    }

    override fun onSensorChanged(event: SensorEvent) {
        if (!recording) return
        if (event.sensor.type == Sensor.TYPE_STEP_COUNTER) {
            val total = event.values[0].toLong()
            logged("steps count:$total t:${System.currentTimeMillis()}")
        }
    }

    override fun onAccuracyChanged(sensor: Sensor?, accuracy: Int) = Unit
    override fun onStatusChanged(provider: String?, status: Int, extras: Bundle?) = Unit
    // Abstract before API 30 and called from a framework handler, so a missing
    // override is an AbstractMethodError that kills the app on Android 7-10 the
    // moment a provider is enabled or disabled (for example GPS turning on).
    override fun onProviderEnabled(provider: String) = Unit
    override fun onProviderDisabled(provider: String) = Unit

    private fun publish(reply: ai.runmax.core.EngineReply) {
        handleCues(reply.cues)
        if (reply.hud.isNotEmpty()) RunmaxBus.publish(reply.hud)
        if (reply.errors.isNotEmpty()) Log.w(TAG, "engine: ${reply.errors}")
    }

    private fun handleCues(cues: List<Cue>) {
        for (cue in cues) {
            if (verboseBeepsOnly && cue.isTone) continue
            speech.announce(cue)
        }
    }

    private fun updateNotification() {
        val hud = RunmaxBus.hud
        val dist = ((hud["dist"]?.toDoubleOrNull() ?: 0.0) / 1000.0).coerceAtLeast(0.0)
        val sec = (hud["elapsed"]?.toDoubleOrNull() ?: 0.0).coerceAtLeast(0.0)
        val pace = (hud["pace"]?.toDoubleOrNull() ?: 0.0).coerceAtLeast(0.0)
        val title = String.format(Locale.US, "%.2f km · %d:%02d", dist, (sec / 60).toInt(), (sec % 60).toInt())
        val text = if (pace > 0) {
            String.format(Locale.US, "%d:%02d /km%s", (pace / 60).toInt(), (pace % 60).toInt(),
                hud["coach"]?.let { " · $it" } ?: "")
        } else {
            hud["coach"].orEmpty()
        }
        val nm = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        nm.notify(NOTIFICATION_ID, buildNotification(title, text))
    }

    private fun buildNotification(title: String, text: String): Notification {
        ensureChannel()
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java),
            pendingFlags(),
        )
        val pause = PendingIntent.getBroadcast(
            this, 1, Intent(this, RecordReceiver::class.java).setAction(ACTION_PAUSE),
            pendingFlags(),
        )
        val stop = PendingIntent.getBroadcast(
            this, 2, Intent(this, RecordReceiver::class.java).setAction(ACTION_STOP),
            pendingFlags(),
        )
        @Suppress("DEPRECATION")
        val builder = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            Notification.Builder(this, CHANNEL_ID)
        } else {
            Notification.Builder(this)
        }
        return builder
            .setContentTitle(title)
            .setContentText(text)
            .setSmallIcon(android.R.drawable.ic_menu_mylocation)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setContentIntent(open)
            .addAction(android.R.drawable.ic_media_pause, "Pause", pause)
            .addAction(android.R.drawable.ic_menu_close_clear_cancel, "Stop", stop)
            .build()
    }

    private fun pendingFlags(): Int =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        } else {
            PendingIntent.FLAG_UPDATE_CURRENT
        }

    private fun ensureChannel() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val nm = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        if (nm.getNotificationChannel(CHANNEL_ID) == null) {
            val ch = NotificationChannel(
                CHANNEL_ID, "Recording", NotificationManager.IMPORTANCE_LOW,
            ).apply {
                description = "Live run status"
                setShowBadge(false)
            }
            nm.createNotificationChannel(ch)
        }
    }

    private fun acquireWakeLock() {
        val pm = getSystemService(Context.POWER_SERVICE) as PowerManager
        wakeLock = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "runmax:recording").apply {
            setReferenceCounted(false)
            acquire(6 * 60 * 60 * 1000L)
        }
    }

    private fun stopRun() {
        if (!recording) {
            stopSelf()
            return
        }
        val reply = engine.command("stop")
        recording = false
        RunmaxBus.running = false
        RunmaxBus.summary = reply.summary
        RunmaxBus.extras = reply.extras
        val sportKey = reply.extras["sport"] ?: "Run"
        RunmaxBus.prDeltas = Prefs.recordBestEfforts(this, sportKey, reply.extras)
        handleCues(reply.cues)
        speech.speak("Run stopped.")
        // One tiny record per run powers the fitness trend; no database.
        Prefs.addRun(this, reply.summary["effort"]?.toDoubleOrNull() ?: 0.0)
        Prefs.addRunRecord(
            this,
            sportKey,
            reply.summary["dist"]?.toDoubleOrNull() ?: 0.0,
            reply.summary["time"]?.toDoubleOrNull() ?: 0.0,
            reply.summary["elev"]?.toDoubleOrNull() ?: 0.0,
            reply.summary["effort"]?.toDoubleOrNull() ?: 0.0,
            reply.summary["cal"]?.toDoubleOrNull() ?: 0.0,
        )
        saveActivity()
        rememberRoute()
        matchSegments()
        // Saved: the journal has no further purpose.
        journal.finish()
        bleHr?.disconnect()
        lm.removeUpdates(this)
        sensorManager.unregisterListener(this)
        ticker?.removeCallbacksAndMessages(null)
        wakeLock?.let { if (it.isHeld) it.release() }
        wakeLock = null
        stopForeground(true)
        stopSelf()
    }

    /**
     * Keep the route of this run, thinned by Rust, so the Fitness screen can
     * turn it into a segment.
     */
    private fun rememberRoute() {
        try {
            val out = engine.raw("segdef name:Route min:25")
            val line = out.lineSequence().firstOrNull { it.startsWith("segdef|") } ?: return
            val dist = Regex("dist=([0-9.]+)").find(line)?.groupValues?.get(1)?.toDoubleOrNull() ?: 0.0
            val pts = line.substringAfter("pts=", "")
            if (pts.isNotBlank()) Prefs.saveLastRoute(this, dist, pts)
        } catch (e: Exception) {
            Log.e(TAG, "could not keep the route", e)
        }
    }

    /**
     * Match every saved route against this run. The engine does the geometry;
     * the shell keeps the best time, which is the only memory a segment needs.
     */
    private fun matchSegments() {
        val segs = Prefs.segments(this)
        if (segs.isEmpty()) return
        val lines = mutableListOf<String>()
        for (s in segs) {
            try {
                val out = engine.raw("segmatch pts:${s.pts}")
                val line = out.lineSequence().firstOrNull { it.startsWith("segmatch|") } ?: continue
                if (!line.contains("found=1")) continue
                val time = Regex("time=([0-9.]+)").find(line)
                    ?.groupValues?.get(1)?.toDoubleOrNull() ?: continue
                val pr = Prefs.setSegmentBest(this, s.name, time)
                lines.add(s.name + "  " + clock(time) + if (pr) "  PR" else "")
            } catch (e: Exception) {
                Log.e(TAG, "segment ${s.name} failed", e)
            }
        }
        RunmaxBus.segmentLines = lines
    }

    private fun clock(sec: Double): String =
        String.format(Locale.US, "%d:%02d", (sec / 60).toInt(), (sec % 60).toInt())

    /** GPX is written by Rust; Kotlin only picks the directory. */
    private fun saveActivity() {
        try {
            val gpx = engine.raw("gpx $startedIso").trim().replace("\\n", "\n")
            if (gpx.startsWith("<?xml")) {
                val dir = getExternalFilesDir("activities") ?: filesDir
                dir.mkdirs()
                val name = "runmax-${System.currentTimeMillis()}.gpx"
                java.io.File(dir, name).writeText(gpx)
                Log.i(TAG, "saved $name")
            }
        } catch (e: Exception) {
            Log.e(TAG, "could not save activity", e)
        }
    }

    override fun onDestroy() {
        ticker?.removeCallbacksAndMessages(null)
        if (recording) stopRun()
        bleHr?.disconnect()
        speech.shutdown()
        engine.close()
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    companion object {
        private const val TAG = "RunmaxService"
        private const val CHANNEL_ID = "runmax_recording"
        private const val NOTIFICATION_ID = 42

        const val ACTION_START = "ai.runmax.START"
        const val ACTION_PAUSE = "ai.runmax.PAUSE"
        const val ACTION_RESUME = "ai.runmax.RESUME"
        const val ACTION_STOP = "ai.runmax.STOP"
        const val ACTION_RECOVER = "ai.runmax.RECOVER"
    }
}
