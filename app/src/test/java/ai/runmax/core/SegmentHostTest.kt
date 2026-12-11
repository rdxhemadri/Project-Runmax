package ai.runmax.core

import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.Locale

/**
 * Segment commands through the real JNI bridge: a recorded route becomes a
 * segment, and the same route matched again gives a time.
 *
 * Mirrors Strava's documented behaviour that a segment is timed between the
 * matched track points, with no interpolation, and rejects a pass that covers
 * less than the route.
 */
class SegmentHostTest {

    private fun line(out: String, prefix: String): String =
        out.lineSequence().firstOrNull { it.startsWith(prefix) } ?: ""

    /** 1 Hz fixes moving north at 2.78 m/s (0.000025 deg per step). */
    private fun run(e: Engine, steps: Int, lat0: Double = 52.5) {
        e.command("config pace:300 maxhr:190 weight:70; start t:1000")
        var lat = lat0
        for (i in 0 until steps) {
            lat += 0.000025
            val fix = String.format(
                Locale.US,
                "fix t:%d lat:%.6f lon:13.400000 alt:10 speed:2.78 acc:5",
                1000 + i * 1000L,
                lat,
            )
            e.command(fix)
        }
        e.command("stop")
    }

    @Test
    fun aSavedRouteBecomesASegmentAndMatchesAgain() {
        val e = Engine()
        run(e, 1200)

        val def = line(e.raw("segdef name:Park loop min:5"), "segdef|")
        assertTrue("no segdef reply: $def", def.isNotEmpty())
        val pts = Regex("pts=([^\n]+)").find(def)?.groupValues?.get(1).orEmpty()
        assertTrue("segment has no points", pts.split(',').size >= 4)

        val out = e.raw("segmatch pts:$pts")
        assertTrue("def=$def\nout=$out", out.contains("found=1"))
        val time = Regex("time=([0-9.]+)").find(out)?.groupValues?.get(1)?.toDoubleOrNull()
        // The route is ~33 m at 2.78 m/s, so a pass takes about 12 s.
        assertTrue("no time in $out", time != null && time > 5.0)
        e.close()
    }

    @Test
    fun aRouteElsewhereDoesNotMatch() {
        val e = Engine()
        run(e, 1200)
        val def = line(e.raw("segdef min:5"), "segdef|")
        val pts = Regex("pts=([^\n]+)").find(def)?.groupValues?.get(1).orEmpty()
        e.close()

        // Same shape, 5 km away: no pass over this ground.
        val other = Engine()
        run(other, 1200, lat0 = 52.55)
        val out = other.raw("segmatch pts:$pts")
        assertTrue(out, out.contains("found=0"))
        other.close()
    }
}
