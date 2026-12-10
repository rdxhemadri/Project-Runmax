package ai.runmax

import android.content.Intent
import android.os.Build
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File

/**
 * First half of the crash-recovery check on an emulator.
 *
 * This test only *starts* a real run through the real service, so a real
 * `run.journal` exists on disk. The rest of the flow lives outside the test
 * process, because a force-stop would kill the test that ordered it:
 *
 *  1. this test: start the run,
 *  2. the shell script: feed GPS fixes, then `am force-stop ai.runmax`,
 *  3. the shell script: start MainActivity again and look for the dialog.
 */
@RunWith(AndroidJUnit4::class)
class CrashRecoveryStartTest {

    @Test
    fun startingARunWritesAJournal() {
        val ctx = InstrumentationRegistry.getInstrumentation().targetContext
        val journal = File(ctx.filesDir, "run.journal")
        File(ctx.filesDir, "run.progress").delete()
        journal.delete()

        val start = Intent(ctx, RecordService::class.java).setAction(RecordService.ACTION_START)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            ctx.startForegroundService(start)
        } else {
            ctx.startService(start)
        }

        val deadline = System.currentTimeMillis() + 20_000
        while (System.currentTimeMillis() < deadline && !journal.exists()) {
            Thread.sleep(200)
        }
        assertTrue("no run.journal appeared in ${ctx.filesDir}", journal.exists())

        while (System.currentTimeMillis() < deadline && RunmaxBus.hud.isEmpty()) {
            Thread.sleep(200)
        }
        assertTrue("the engine never published a run", RunmaxBus.hud.isNotEmpty())

        // The writer flushes every two seconds; the script's GPS fixes force the
        // buffered `config`/`start` lines out after this point.
        Thread.sleep(2_000)
    }
}
