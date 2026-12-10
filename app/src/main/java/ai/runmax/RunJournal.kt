package ai.runmax

import ai.runmax.core.Engine
import java.io.BufferedWriter
import java.io.File

/**
 * An append-only log of the commands a run sent to the engine, so a run that
 * Android kills (low memory, force stop, battery pull, a crash) can be rebuilt.
 *
 * The engine is deterministic: the same `config`, `start` and `fix` lines in the
 * same order give the same distance, time, splits and best efforts. Recording
 * the inputs is therefore enough, and no engine state has to be serialised.
 *
 * Cost: about 90 bytes per GPS fix, so roughly 650 KB for a two-hour run. Writes
 * are buffered and flushed every two seconds, which costs less than the GPS
 * radio that is already running.
 *
 * No Android types: the unit tests build a journal in a temp folder and replay
 * it into a real engine on the build machine.
 */
class RunJournal(private val dir: File) {

    private val file = File(dir, FILE_NAME)
    private val progress = File(dir, PROGRESS_NAME)
    private var out: BufferedWriter? = null
    private var lastFlush = 0L
    private var bytes = 0L

    /** True when a run started but never closed cleanly. */
    fun hasPending(): Boolean {
        // A live writer holds the last seconds in memory; a reader must still see
        // everything the engine has already accepted.
        out?.flush()
        return file.exists() && file.length() > 0
    }

    /** A short human line about the unfinished run, or "" when nothing is known. */
    fun pendingInfo(): String =
        if (progress.exists()) progress.readText().trim() else ""

    /** Start a new journal. Any older unfinished one is replaced. */
    @Synchronized
    fun begin() {
        dir.mkdirs()
        out?.close()
        file.writeText("")
        bytes = 0
        lastFlush = System.currentTimeMillis()
        out = file.bufferedWriter()
    }

    /** The run was saved normally: forget it. */
    @Synchronized
    fun finish() {
        try {
            out?.flush()
        } catch (e: Exception) {
            // A full disk must not stop the run from being saved to Prefs.
        }
        out?.close()
        out = null
        file.delete()
        progress.delete()
    }

    /**
     * Add one command line. Silently stops at [MAX_BYTES] so a week-long
     * recording cannot fill the phone: the engine has already accepted the
     * lines, and a partial recovery is better than a full disk.
     */
    @Synchronized
    fun append(line: String) {
        val w = out ?: return
        if (bytes > MAX_BYTES) return
        // The very first lines (`config`, `start`) must survive a kill in the
        // first seconds, before any GPS fix has arrived to trigger a flush.
        val first = bytes == 0L
        try {
            w.write(line)
            w.write("\n")
            bytes += line.length + 1
            val now = System.currentTimeMillis()
            if (first || now - lastFlush > 2000) {
                lastFlush = now
                w.flush()
            }
        } catch (e: Exception) {
            // Keep recording in memory even when the file write fails.
            out = null
        }
    }

    /** Overwrite the one-line progress snapshot shown in the recovery dialog. */
    fun appendProgress(text: String) {
        try {
            dir.mkdirs()
            progress.writeText(text)
        } catch (e: Exception) {
            // Display only: no reason to fail a run for this.
        }
    }

    /** Every recorded command, in order. */
    fun lines(): List<String> {
        out?.flush()
        if (!file.exists()) return emptyList()
        return try {
            file.readLines().filter { it.isNotBlank() }
        } catch (e: Exception) {
            emptyList()
        }
    }

    /** Feed the recorded commands into a fresh engine. Returns the line count. */
    fun replayInto(engine: Engine): Int {
        var n = 0
        for (line in lines()) {
            engine.command(line)
            n++
        }
        return n
    }

    private companion object {
        const val FILE_NAME = "run.journal"
        const val PROGRESS_NAME = "run.progress"
        const val MAX_BYTES = 20L * 1024 * 1024
    }
}
