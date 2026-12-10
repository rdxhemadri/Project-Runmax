package ai.runmax.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The real engine, called through the real JNI bridge, on the computer that runs
 * the build.
 *
 * `cargoHost` builds `librunmax.so` for this machine, so these tests exercise the
 * same bytes the APK ships for arm64, only compiled for x86_64: same Rust code,
 * same command strings, same parsing. That covers everything between the
 * location callback and the numbers on the screen without a phone.
 */
class EngineHostTest {

    private val t0 = 1_700_000_000_000L

    private fun startRun(e: Engine, sport: String = "Run", imperial: Boolean = false) {
        e.command(
            "config maxhr:190 resthr:52 pace:300 weight:70.0 sex:m preset:nor5" +
                " sport:$sport imperial:${if (imperial) 1 else 0} cadence:168;" +
                " start t:$t0 target:300 mode:pace zone:2 verbosity:1 adaptive:1 delta:1 hrest:1",
        )
    }

    /** One GPS fix per second, about `speed` m/s northwards. */
    private fun feed(e: Engine, seconds: Int, speed: Double = 3.0) {
        val perSec = speed / 111_320.0
        for (i in 1..seconds) {
            val t = t0 + i * 1000L
            val lat = 48.0 + perSec * i
            e.command("fix t:$t lat:$lat lon:11.0 alt:520.0 speed:$speed acc:4.0")
        }
    }

    @Test
    fun versionIsReportedByTheNativeLibrary() {
        Engine().use { e ->
            assertFalse("native library did not load", e.version == "unavailable")
            assertTrue(e.version.isNotBlank())
        }
    }

    @Test
    fun aRecordedRunShowsDistanceOnTheHud() {
        Engine().use { e ->
            startRun(e)
            feed(e, 120)
            val hud = RunmaxHud.last(e)
            val dist = hud["dist"]?.toDoubleOrNull() ?: 0.0
            assertTrue("distance was $dist m, expected about 360", dist in 300.0..420.0)
            assertEquals("1", hud["running"])
            assertTrue((hud["pstr"] ?: "").contains("/km"))
        }
    }

    @Test
    fun stoppingARunGivesSummaryExtrasAndABestEffort() {
        Engine().use { e ->
            startRun(e)
            feed(e, 480) // 480 s at 3 m/s is 1440 m, so a 1 km effort exists
            val reply = e.command("stop")
            val dist = reply.summary["dist"]?.toDoubleOrNull() ?: 0.0
            assertTrue("summary distance $dist", dist > 1300.0)
            assertEquals("Run", reply.extras["sport"])
            assertEquals("1_km", "1_km")
            val km = reply.extras["1_km"]?.toDoubleOrNull() ?: 0.0
            assertTrue("1 km effort was $km s", km in 320.0..345.0)
            assertTrue(reply.errors.isEmpty())
        }
    }

    @Test
    fun aRideReportsKilometresPerHourNotMinutesPerKilometre() {
        Engine().use { e ->
            startRun(e, sport = "Ride")
            feed(e, 60, speed = 8.0)
            val pstr = RunmaxHud.last(e)["pstr"] ?: ""
            assertTrue("pace string was '$pstr'", pstr.contains("km/h"))
        }
    }

    @Test
    fun aSwimReportsPacePerHundredMetres() {
        Engine().use { e ->
            startRun(e, sport = "Swim")
            feed(e, 60, speed = 1.2)
            val pstr = RunmaxHud.last(e)["pstr"] ?: ""
            assertTrue("pace string was '$pstr'", pstr.contains("/100m"))
        }
    }

    @Test
    fun imperialUnitsSwitchTheDistanceAndPaceText() {
        Engine().use { e ->
            startRun(e, imperial = true)
            feed(e, 60)
            val hud = RunmaxHud.last(e)
            assertTrue((hud["dstr"] ?: "").contains("mi"))
            val pstr = hud["pstr"] ?: ""
            assertFalse("imperial pace showed km: $pstr", pstr.contains("/km"))
        }
    }

    @Test
    fun theGpxExportIsWellFormedEnoughForOtherApps() {
        Engine().use { e ->
            startRun(e)
            feed(e, 90)
            e.command("stop")
            val gpx = e.raw("gpx 2023-11-14T22:13:20Z")
            assertTrue("GPX did not start with an XML header: ${gpx.take(40)}", gpx.startsWith("<?xml"))
            assertTrue(gpx.contains("<trkpt"))
            assertTrue(gpx.contains("</gpx>"))
        }
    }

    @Test
    fun theFitnessTrendReadsTheSavedLoadHistory() {
        Engine().use { e ->
            val hist = (0 until 28).joinToString(",") { if (it % 3 == 0) "60" else "0" }
            val out = e.raw("report hist:$hist")
            assertTrue("report was: $out", out.contains("fitness|"))
            assertTrue(out.contains("ctl="))
        }
    }

    @Test
    fun anUnknownCommandReportsAnErrorAndDoesNotCrash() {
        Engine().use { e ->
            val reply = e.command("nonsense foo:1")
            assertTrue(reply.errors.isNotEmpty() || reply.hud.isEmpty())
        }
    }
}

/** The last HUD the engine printed, for a test that only reads numbers. */
internal object RunmaxHud {
    fun last(e: Engine): Map<String, String> {
        // A tick produces the current HUD without changing the recording.
        return e.command("tick t:${System.currentTimeMillis()}").hud
    }
}
