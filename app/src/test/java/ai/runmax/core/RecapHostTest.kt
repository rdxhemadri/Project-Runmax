package ai.runmax.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.Locale

/**
 * Week / month / year recaps through the real JNI bridge.
 *
 * The reference day is fixed (20799 = 2026-12-12, a Saturday) so the assertions
 * do not depend on when the test runs.
 */
class RecapHostTest {

    private fun fields(out: String, prefix: String): Map<String, String> {
        val line = out.lineSequence().firstOrNull { it.startsWith(prefix) } ?: return emptyMap()
        val map = LinkedHashMap<String, String>()
        for (part in line.substringAfter('|').split(';')) {
            val i = part.indexOf('=')
            if (i > 0) map[part.substring(0, i)] = part.substring(i + 1)
        }
        return map
    }

    private val runs = listOf(
        "20793,Run,5000,1500,30,20,300", // previous week
        "20794,Run,10000,3000,100,50,600", // Monday
        "20799,Run,5000,1800,20,30,300",
        "20799,Ride,20000,3600,50,20,400",
    ).joinToString("|")

    @Test
    fun weekRecapAddsDistanceRunsAndThePreviousWeek() {
        val e = Engine()
        val out = e.raw("recap period:week ref:20799 runs:$runs")
        val f = fields(out, "recap|")
        assertTrue("no recap record: $out", f.isNotEmpty())
        assertEquals("2026", f["label"]?.takeLast(4))
        assertEquals(3, f["runs"]?.toInt())
        assertEquals(35_000.0, f["dist"]!!.toDouble(), 0.5)
        assertEquals(2, f["active"]?.toInt())
        assertEquals(1, f["prev_runs"]?.toInt())
        assertEquals(5_000.0, f["prev_dist"]!!.toDouble(), 0.5)
        assertEquals("Ride", f["longest_sport"])

        // Two sports and seven day bars come back as separate records.
        assertEquals(2, out.lineSequence().count { it.startsWith("sport|") })
        assertEquals(7, out.lineSequence().count { it.startsWith("bar|") })
        e.close()
    }

    @Test
    fun monthYearAndAllTimeCoverTheRightRuns() {
        val e = Engine()
        val month = fields(e.raw("recap period:month ref:20799 runs:$runs"), "recap|")
        // 6 Dec is in the previous week but still in December.
        assertEquals(4, month["runs"]?.toInt())
        val year = fields(e.raw("recap period:year ref:20799 runs:$runs"), "recap|")
        assertEquals(4, year["runs"]?.toInt())
        assertEquals(12, e.raw("recap period:year ref:20799 runs:$runs")
            .lineSequence().count { it.startsWith("bar|") })
        val all = fields(e.raw("recap period:all ref:20799 runs:$runs"), "recap|")
        assertEquals(4, all["runs"]?.toInt())
        e.close()
    }

    @Test
    fun noHistoryIsAnEmptyRecapNotAnError() {
        val e = Engine()
        val out = e.raw("recap period:week ref:20799")
        assertTrue(out, out.startsWith("recap|"))
        assertEquals(0, fields(out, "recap|")["runs"]?.toInt())
        assertTrue("no error expected: $out", !out.contains("err|"))
        e.close()
    }

    @Test
    fun stopPublishesKilometreSplits() {
        val e = Engine()
        e.command("config pace:300 maxhr:190 weight:70; start t:1000")
        var lat = 51.0
        for (i in 0 until 400) {
            lat += 0.000036
            e.command(
                String.format(
                    Locale.US,
                    "fix t:%d lat:%.6f lon:0.0 alt:20 speed:4.0 acc:5",
                    1000 + i * 1000L,
                    lat,
                ),
            )
        }
        val stop = e.command("stop")
        val splits = stop.extras["splits"].orEmpty()
        assertTrue("no splits in ${stop.extras}", splits.isNotEmpty())
        // 1.6 km: one full kilometre and one partial split.
        assertEquals(2, splits.split('_').size)
        e.close()
    }
}
