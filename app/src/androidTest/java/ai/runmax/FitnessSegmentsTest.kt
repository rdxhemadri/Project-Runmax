package ai.runmax

import android.content.Context
import android.content.Intent
import android.os.Build
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File

/**
 * Second emulator check, first half: a run that finishes and keeps its route.
 *
 * The test has to do the stopping itself. `am instrument` kills the app process
 * when it ends, so a service started here would be gone before the shell script
 * could send `am startservice ACTION_STOP`. Instead the test starts the run,
 * waits until the shell has fed enough GPS fixes, sends the real stop action and
 * waits for the save path to finish.
 *
 * The shell script then reopens the app and checks that the Fitness screen draws
 * the SEGMENTS section and adds the route when the button is pressed.
 */
@RunWith(AndroidJUnit4::class)
class FitnessSegmentsTest {

    @Test
    fun aFinishedRunKeepsItsRoute() {
        val ctx = InstrumentationRegistry.getInstrumentation().targetContext
        val journal = File(ctx.filesDir, "run.journal")

        // A clean athlete: no old route, no old segment, no old journal.
        ctx.getSharedPreferences("runmax", Context.MODE_PRIVATE).edit().clear().commit()
        journal.delete()
        File(ctx.filesDir, "run.progress").delete()

        val start = Intent(ctx, RecordService::class.java).setAction(RecordService.ACTION_START)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            ctx.startForegroundService(start)
        } else {
            ctx.startService(start)
        }

        // The script runs `adb emu geo fix` in a loop while this test is running.
        // Wait for a distance a route can be read from, not just one fix.
        val fixDeadline = System.currentTimeMillis() + 120_000
        var dist = 0.0
        while (System.currentTimeMillis() < fixDeadline) {
            dist = RunmaxBus.hud["dist"]?.toDoubleOrNull() ?: 0.0
            if (dist > 30.0) break
            Thread.sleep(250)
        }
        assertTrue("no GPS fixes reached the engine (dist=$dist)", dist > 30.0)

        val stop = Intent(ctx, RecordService::class.java).setAction(RecordService.ACTION_STOP)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            ctx.startForegroundService(stop)
        } else {
            ctx.startService(stop)
        }

        // RunJournal.finish() deletes the file on the normal save path.
        val saveDeadline = System.currentTimeMillis() + 60_000
        while (System.currentTimeMillis() < saveDeadline && journal.exists()) {
            Thread.sleep(250)
        }
        assertTrue("the run was not saved: run.journal is still on disk", !journal.exists())

        val last = Prefs.lastRoute(ctx)
        assertTrue("the finished run kept no route", last != null && last.second.isNotBlank())
        assertTrue("no segment should exist before the button is pressed", Prefs.segments(ctx).isEmpty())
    }
}
