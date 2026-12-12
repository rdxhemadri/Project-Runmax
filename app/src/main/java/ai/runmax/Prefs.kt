package ai.runmax

import android.content.Context
import android.content.SharedPreferences
import java.util.Locale

/**
 * Athlete settings.
 *
 * Kept deliberately small and flat so the settings screen is one dialog and the
 * whole file can be eyeballed: every value here changes how the engine behaves,
 * and none of it is hidden behind a "smart" default.
 */
data class RunConfig(
    val maxHr: Int = 190,
    val restHr: Int = 52,
    val thresholdPace: Int = 300,
    val weight: Double = 70.0,
    val sex: String = "m",
    val preset: String = "nor5",
    val imperial: Boolean = false,
    val cadence: Int = 168,
    val targetPace: Int = 360,
    val goalMeters: Int = 0,
    val goalPace: Int = 360,
    val zone: Int = 2,
    val verbosity: Int = 1,
    val mode: String = "pace",
    val workout: String = "",
    /** Intensity zone 1..6 to hold; 0 keeps the plain pace-target behaviour. */
    val intensity: Int = 0,
    /** Let the D' reserve and pace fade move the target within +/-6 %. */
    val adaptive: Boolean = true,
    /** Speak the cumulative schedule delta every two minutes. */
    val deltaCues: Boolean = true,
    /** Bonded BLE heart-rate strap address, empty for none. */
    val hrSource: String = "",
    /** Sport key: Run, TrailRun, Ride, Swim, Hike, WeightTraining, ... */
    val sport: String = "Run",
    /** Weekly distance goal in metres; 0 keeps the goal line off. */
    val weekGoalMeters: Int = 0,
)

object Prefs {
    private const val FILE = "runmax"
    private const val KEY_HIST = "hist"
    private const val KEY_PRS = "prs"
    private const val KEY_SEGMENTS = "segments"
    private const val KEY_LAST_ROUTE = "last_route"
    private const val KEY_RUNS = "runs"
    private const val MAX_SEGMENTS = 20
    private const val MAX_RUNS = 500
    private val EFFORT_KEYS = listOf("1_km", "1_mile", "5_km", "10_km")
    private lateinit var sp: SharedPreferences

    fun init(context: Context) {
        if (!::sp.isInitialized) {
            sp = context.getSharedPreferences(FILE, Context.MODE_PRIVATE)
        }
    }

    fun load(context: Context): RunConfig {
        init(context)
        val d = RunConfig()
        return RunConfig(
            maxHr = sp.getInt("max_hr", d.maxHr),
            restHr = sp.getInt("rest_hr", d.restHr),
            thresholdPace = sp.getInt("threshold_pace", d.thresholdPace),
            weight = sp.getFloat("weight", d.weight.toFloat()).toDouble(),
            sex = sp.getString("sex", d.sex) ?: d.sex,
            preset = sp.getString("preset", d.preset) ?: d.preset,
            imperial = sp.getBoolean("imperial", d.imperial),
            cadence = sp.getInt("cadence", d.cadence),
            targetPace = sp.getInt("target_pace", d.targetPace),
            goalMeters = sp.getInt("goal_m", d.goalMeters),
            goalPace = sp.getInt("goal_pace", d.goalPace),
            zone = sp.getInt("zone", d.zone),
            verbosity = sp.getInt("verbosity", d.verbosity),
            mode = sp.getString("mode", d.mode) ?: d.mode,
            workout = sp.getString("workout", d.workout) ?: d.workout,
            intensity = sp.getInt("intensity", d.intensity),
            adaptive = sp.getBoolean("adaptive", d.adaptive),
            deltaCues = sp.getBoolean("delta_cues", d.deltaCues),
            hrSource = sp.getString("hr_source", d.hrSource) ?: d.hrSource,
            sport = sp.getString("sport", d.sport) ?: d.sport,
            weekGoalMeters = sp.getInt("week_goal_m", d.weekGoalMeters),
        )
    }

    /**
     * One finished run, kept as plain text so week/month/year recaps need no
     * database. `day` is the local epoch day (days since 1970-01-01).
     */
    data class RunEntry(
        val day: Long,
        val sport: String,
        val distM: Double,
        val timeS: Double,
        val elevM: Double,
        val effort: Double,
        val cal: Double,
    )

    fun addRunRecord(
        context: Context,
        sport: String,
        distM: Double,
        timeS: Double,
        elevM: Double,
        effort: Double,
        cal: Double,
    ) {
        init(context)
        if (distM <= 0.0 || timeS <= 0.0) return
        val day = System.currentTimeMillis() / 86_400_000L
        val clean = sport.replace('|', ' ').replace(',', ' ').replace('\t', ' ').ifBlank { "Run" }
        val line = String.format(
            Locale.US,
            "%d\t%s\t%.0f\t%.0f\t%.0f\t%.0f\t%.0f",
            day, clean, distM, timeS, elevM, effort, cal,
        )
        val old = sp.getString(KEY_RUNS, "")?.lineSequence()
            ?.filter { it.isNotBlank() }
            ?.toList().orEmpty()
        sp.edit().putString(KEY_RUNS, (old + line).takeLast(MAX_RUNS).joinToString("\n")).apply()
    }

    /** Saved runs, oldest first. */
    fun runRecords(context: Context): List<RunEntry> {
        init(context)
        return sp.getString(KEY_RUNS, "")?.lineSequence()?.mapNotNull { line ->
            val f = line.split('\t')
            if (f.size < 4) return@mapNotNull null
            val day = f[0].toLongOrNull() ?: return@mapNotNull null
            RunEntry(
                day = day,
                sport = f[1],
                distM = f[2].toDoubleOrNull() ?: 0.0,
                timeS = f[3].toDoubleOrNull() ?: 0.0,
                elevM = f.getOrNull(4)?.toDoubleOrNull() ?: 0.0,
                effort = f.getOrNull(5)?.toDoubleOrNull() ?: 0.0,
                cal = f.getOrNull(6)?.toDoubleOrNull() ?: 0.0,
            )
        }?.toList().orEmpty()
    }

    /**
     * The engine's `runs:` argument: `|` separated records, `,` fields. Empty
     * when there is no history, which the engine reads as zero runs.
     */
    fun runRecordsParam(context: Context): String =
        runRecords(context).joinToString("|") { r ->
            String.format(
                Locale.US,
                "%d,%s,%.0f,%.0f,%.0f,%.0f,%.0f",
                r.day, r.sport, r.distM, r.timeS, r.elevM, r.effort, r.cal,
            )
        }

    /** Stored personal records as `sport:distance -> seconds`, for the log. */
    fun personalRecords(context: Context): Map<String, Double> {
        init(context)
        val prs = LinkedHashMap<String, Double>()
        sp.getString(KEY_PRS, "")?.split(',')?.forEach { item ->
            val parts = item.split('=')
            if (parts.size == 2) {
                val t = parts[1].toDoubleOrNull()
                if (t != null && t > 0.0) prs[parts[0]] = t
            }
        }
        return prs
    }

    /**
     * Append one finished run to the local load history.
     *
     * The engine has no filesystem by design, so the shell keeps the smallest
     * thing that supports a fitness trend: one (day, effort) pair per run,
     * capped at 56 days. That is a few hundred bytes, not a database.
     */
    fun addRun(context: Context, effort: Double) {
        init(context)
        val day = System.currentTimeMillis() / 86_400_000L
        val map = LinkedHashMap<Long, Double>()
        sp.getString(KEY_HIST, "")?.split(',')?.forEach { item ->
            val parts = item.split(':')
            if (parts.size == 2) {
                val d = parts[0].toLongOrNull()
                val v = parts[1].toDoubleOrNull()
                if (d != null && v != null) map[d] = v
            }
        }
        map[day] = (map[day] ?: 0.0) + effort.coerceAtLeast(0.0)
        val cutoff = day - 56
        val text = map.entries
            .filter { it.key >= cutoff }
            .sortedBy { it.key }
            .joinToString(",") { "${it.key}:${it.value.toInt()}" }
        sp.edit().putString(KEY_HIST, text).apply()
    }

    /** Daily load, oldest first, for the last `days` days (zero-filled). */
    fun dailyLoads(context: Context, days: Int = 28): List<Double> {
        init(context)
        val today = System.currentTimeMillis() / 86_400_000L
        val map = HashMap<Long, Double>()
        sp.getString(KEY_HIST, "")?.split(',')?.forEach { item ->
            val parts = item.split(':')
            if (parts.size == 2) {
                val d = parts[0].toLongOrNull()
                val v = parts[1].toDoubleOrNull()
                if (d != null && v != null) map[d] = v
            }
        }
        return (days - 1 downTo 0).map { back -> map[today - back] ?: 0.0 }
    }

    /**
     * Compare this run's best efforts with the stored PRs and keep the faster
     * ones. Returns the improvements in seconds (positive = a new PR).
     *
     * Keyed by `sport:distance` so a ride's 20 km never overwrites a run's
     * 5 km. The whole store is a few hundred bytes of text.
     */
    fun recordBestEfforts(context: Context, sport: String, extras: Map<String, String>): Map<String, Double> {
        init(context)
        val prs = HashMap<String, Double>()
        sp.getString(KEY_PRS, "")?.split(',')?.forEach { item ->
            val parts = item.split('=')
            if (parts.size == 2) {
                val t = parts[1].toDoubleOrNull()
                if (t != null && t > 0.0) prs[parts[0]] = t
            }
        }
        val deltas = HashMap<String, Double>()
        for (key in EFFORT_KEYS) {
            val time = extras[key]?.toDoubleOrNull() ?: continue
            if (time <= 0.0) continue
            val id = "$sport:$key"
            val previous = prs[id]
            if (previous == null || time < previous) {
                if (previous != null) deltas[key] = previous - time
                prs[id] = time
            }
        }
        sp.edit()
            .putString(KEY_PRS, prs.entries.joinToString(",") { "${it.key}=${it.value}" })
            .apply()
        return deltas
    }

    /**
     * A route kept from a finished run. `pts` is the engine's `lat,lon,...`
     * list, `bestSeconds` the fastest matched pass over it (0 = never matched).
     */
    data class SavedSegment(val name: String, val bestSeconds: Double, val pts: String)

    /** Local segments, oldest first. A few KB of text, no database. */
    fun segments(context: Context): List<SavedSegment> {
        init(context)
        val text = sp.getString(KEY_SEGMENTS, "") ?: return emptyList()
        return text.split('\n').mapNotNull { line ->
            val f = line.split('\t')
            if (f.size != 3) null
            else SavedSegment(f[0], f[1].toDoubleOrNull() ?: 0.0, f[2])
        }
    }

    private fun writeSegments(list: List<SavedSegment>) {
        sp.edit()
            .putString(
                KEY_SEGMENTS,
                list.joinToString("\n") { "${it.name}\t${it.bestSeconds}\t${it.pts}" },
            )
            .apply()
    }

    /** Add a route, replacing one with the same name. Empty routes are ignored. */
    fun addSegment(context: Context, name: String, pts: String) {
        init(context)
        if (pts.isBlank()) return
        val clean = name.replace('\t', ' ').replace('\n', ' ').ifBlank { "Route" }
        val list = segments(context).filter { it.name != clean }.toMutableList()
        list.add(SavedSegment(clean, 0.0, pts))
        writeSegments(list.takeLast(MAX_SEGMENTS))
    }

    /**
     * Keep the time when it beats the stored one. Returns true on a new best, so
     * the saved card can say PR instead of just showing a time.
     */
    fun setSegmentBest(context: Context, name: String, seconds: Double): Boolean {
        init(context)
        if (seconds <= 0.0) return false
        val list = segments(context)
        val i = list.indexOfFirst { it.name == name }
        if (i < 0) return false
        val old = list[i]
        if (old.bestSeconds > 0.0 && old.bestSeconds <= seconds) return false
        val copy = list.toMutableList()
        copy[i] = old.copy(bestSeconds = seconds)
        writeSegments(copy)
        return true
    }

    /**
     * The route of the last finished run, so the Fitness screen can turn it into
     * a segment later (the engine that recorded it is already gone).
     */
    fun saveLastRoute(context: Context, distM: Double, pts: String) {
        init(context)
        sp.edit().putString(KEY_LAST_ROUTE, String.format(Locale.US, "%.0f|%s", distM, pts)).apply()
    }

    fun lastRoute(context: Context): Pair<Double, String>? {
        init(context)
        val text = sp.getString(KEY_LAST_ROUTE, "") ?: return null
        val bar = text.indexOf('|')
        if (bar <= 0) return null
        val dist = text.substring(0, bar).toDoubleOrNull() ?: return null
        val pts = text.substring(bar + 1)
        if (pts.isBlank()) return null
        return dist to pts
    }

    fun save(context: Context, c: RunConfig) {
        init(context)
        sp.edit()
            .putInt("max_hr", c.maxHr)
            .putInt("rest_hr", c.restHr)
            .putInt("threshold_pace", c.thresholdPace)
            .putFloat("weight", c.weight.toFloat())
            .putString("sex", c.sex)
            .putString("preset", c.preset)
            .putBoolean("imperial", c.imperial)
            .putInt("cadence", c.cadence)
            .putInt("target_pace", c.targetPace)
            .putInt("goal_m", c.goalMeters)
            .putInt("goal_pace", c.goalPace)
            .putInt("zone", c.zone)
            .putInt("verbosity", c.verbosity)
            .putString("mode", c.mode)
            .putString("workout", c.workout)
            .putInt("intensity", c.intensity)
            .putBoolean("adaptive", c.adaptive)
            .putBoolean("delta_cues", c.deltaCues)
            .putString("hr_source", c.hrSource)
            .putString("sport", c.sport)
            .putInt("week_goal_m", c.weekGoalMeters)
            .apply()
    }
}

/** "5:00" -> 300 seconds. Also accepts plain seconds. */
fun parsePace(text: String, fallback: Int): Int {
    val t = text.trim()
    if (t.isEmpty()) return fallback
    return try {
        if (t.contains(':')) {
            val parts = t.split(':')
            val m = parts[0].toInt()
            val s = parts.getOrNull(1)?.toInt() ?: 0
            m * 60 + s
        } else {
            t.toInt()
        }
    } catch (e: NumberFormatException) {
        fallback
    }
}

fun formatPace(sec: Int): String = String.format(Locale.US, "%d:%02d", sec / 60, sec % 60)
