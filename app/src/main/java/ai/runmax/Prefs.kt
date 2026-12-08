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
)

object Prefs {
    private const val FILE = "runmax"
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
        )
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
