package ai.runmax

import ai.runmax.core.Engine
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/**
 * Crash recovery, tested without Android: the journal is a plain file, and the
 * replay must give exactly the run the engine had before the process died.
 */
class RunJournalTest {

    @get:Rule
    val tmp = TemporaryFolder()

    private val t0 = 1_700_000_000_000L

    /** The same two command lines RecordService.startRun sends. */
    private val startLine =
        "config maxhr:190 resthr:52 pace:300 weight:70.0 sex:m preset:nor5 sport:Run" +
            " imperial:0 cadence:168; start t:$t0 target:300 mode:pace zone:2 verbosity:1" +
            " adaptive:1 delta:1 hrest:1"

    /** The same line RecordService.onLocationChanged sends. */
    private fun fixLine(i: Int, speed: Double = 3.0): String {
        val lat = 48.0 + (speed / 111_320.0) * i
        return "fix t:${t0 + i * 1000L} lat:$lat lon:11.0 alt:520.0 speed:$speed acc:4.0"
    }

    @Test
    fun aFinishedRunLeavesNothingBehind() {
        val journal = RunJournal(tmp.newFolder())
        assertFalse(journal.hasPending())
        journal.begin()
        journal.append(startLine)
        assertTrue(journal.hasPending())
        journal.appendProgress("0.42 km · 2:20 · 2023-11-14T22:13:20Z")
        assertEquals("0.42 km · 2:20 · 2023-11-14T22:13:20Z", journal.pendingInfo())
        journal.finish()
        assertFalse("a saved run must not be offered again", journal.hasPending())
        assertEquals("", journal.pendingInfo())
    }

    @Test
    fun replayGivesTheSameDistanceAndTimeAsTheLiveRun() {
        // 1. A live run: engine fed directly, then stopped.
        val live = Engine()
        val lines = mutableListOf(startLine)
        live.command(startLine)
        for (i in 1..300) {
            val line = fixLine(i)
            lines.add(line)
            live.command(line)
        }
        val liveSummary = live.command("stop").summary
        val liveDist = liveSummary["dist"]?.toDoubleOrNull() ?: 0.0
        val liveTime = liveSummary["time"]?.toDoubleOrNull() ?: 0.0

        // 2. The process dies, and the journal is all that is left.
        val journal = RunJournal(tmp.newFolder())
        journal.begin()
        for (line in lines) journal.append(line)

        // 3. A new engine replays it and stops exactly as the save path does.
        val rebuilt = Engine()
        assertEquals(lines.size, journal.replayInto(rebuilt))
        val summary = rebuilt.command("stop").summary
        val dist = summary["dist"]?.toDoubleOrNull() ?: 0.0
        val time = summary["time"]?.toDoubleOrNull() ?: 0.0

        assertTrue("live run was $liveDist m", liveDist > 700.0)
        assertEquals(liveDist, dist, 0.001)
        assertEquals(liveTime, time, 0.001)
        assertEquals(liveSummary["pace"], summary["pace"])
    }

    @Test
    fun replayKeepsBestEffortsAndTheGpx() {
        val journal = RunJournal(tmp.newFolder())
        journal.begin()
        journal.append(startLine)
        for (i in 1..480) journal.append(fixLine(i)) // 1440 m, so 1 km exists
        val engine = Engine()
        journal.replayInto(engine)
        val reply = engine.command("stop")
        val km = reply.extras["1_km"]?.toDoubleOrNull() ?: 0.0
        assertTrue("1 km effort was $km s", km in 320.0..345.0)
        val gpx = engine.raw("gpx 2023-11-14T22:13:20Z")
        assertTrue(gpx.startsWith("<?xml"))
        assertTrue(gpx.contains("<trkpt"))
    }

    @Test
    fun aTruncatedJournalStillRebuildsTheDistanceItHas() {
        // The phone dies between two flushes, so the last lines are missing.
        val journal = RunJournal(tmp.newFolder())
        journal.begin()
        journal.append(startLine)
        for (i in 1..200) journal.append(fixLine(i))
        val engine = Engine()
        journal.replayInto(engine)
        val dist = engine.command("stop").summary["dist"]?.toDoubleOrNull() ?: 0.0
        assertTrue("partial recovery gave $dist m", dist in 500.0..620.0)
    }

    @Test
    fun anEmptyJournalIsNotReportedAsPending() {
        val journal = RunJournal(tmp.newFolder())
        journal.begin()
        assertFalse("a journal with no lines has nothing to recover", journal.hasPending())
        journal.finish()
        assertFalse(journal.hasPending())
    }
}
