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
 * Second emulator check, first half: a finished run that keeps its route.
 *
 * The journal is written here, not fed by GPS. On the headless emulator
 * `adb emu geo fix` does not reach the app (the recovered card from the
 * crash-recovery check read 0.00 km), so waiting for fixes would test the
 * emulator, not the app. The lines below are exactly the ones
 * `RecordService.onLocationChanged` writes, and the service replays them through
 * the real recovery path, the real save path and the real route extraction.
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

        // 1.4 km north at 3 m/s, 1 Hz. Same command text the service journals.
        val t0 = System.currentTimeMillis() - 3_600_000L
        journal.parentFile?.mkdirs()
        journal.writeText(
            buildString {
                append("config maxhr:190 resthr:52 pace:300 weight:70.0 sex:m preset:nor5")
                append(" sport:Run imperial:0 cadence:168; start t:$t0 target:300")
                append(" mode:pace zone:2 verbosity:1 adaptive:1 delta:1 hrest:1")
                append("\n")
                for (i in 1..480) {
                    val lat = 48.0 + (3.0 / 111_320.0) * i
                    append("fix t:${t0 + i * 1000L} lat:$lat lon:11.0 alt:520.0")
                    append(" speed:3.0 acc:4.0\n")
                }
            },
        )

        val recover = Intent(ctx, RecordService::class.java).setAction(RecordService.ACTION_RECOVER)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            ctx.startForegroundService(recover)
        } else {
            ctx.startService(recover)
        }

        // RunJournal.finish() deletes the file on the normal save path.
        val saveDeadline = System.currentTimeMillis() + 90_000
        while (System.currentTimeMillis() < saveDeadline && journal.exists()) {
            Thread.sleep(250)
        }
        assertTrue("the run was not saved: run.journal is still on disk", !journal.exists())

        val last = Prefs.lastRoute(ctx)
        assertTrue("the finished run kept no route", last != null && last.second.isNotBlank())
        assertTrue("the kept route is too short to be a segment", (last?.first ?: 0.0) > 500.0)
        assertTrue("no segment should exist before the button is pressed", Prefs.segments(ctx).isEmpty())
    }
}
