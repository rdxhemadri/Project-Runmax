package ai.runmax.core

/** A spoken/beeped instruction from the engine. */
data class Cue(val sound: String, val priority: Int, val text: String) {
    val isTone: Boolean get() = sound == "tone"
    val beepFirst: Boolean get() = sound == "beep"
}

/** Everything the HUD renders, already formatted by Rust. */
typealias Hud = Map<String, String>

/** Parsed engine response. */
data class EngineReply(
    val cues: List<Cue> = emptyList(),
    val hud: Hud = emptyMap(),
    val summary: Map<String, String> = emptyMap(),
    /** Best efforts, GAP, FTP and sport for the saved card. */
    val extras: Map<String, String> = emptyMap(),
    val errors: List<String> = emptyList(),
)

/**
 * Thin Kotlin wrapper over the Rust session.
 *
 * Not thread safe by design: the service calls it from the main looper, which is
 * also where location callbacks land, so there is exactly one thread and no
 * locking in the hot path.
 */
class Engine : AutoCloseable {
    private var handle: Long = Native.nativeNew()

    val version: String get() = if (handle == 0L) "unavailable" else Native.nativeVersion()

    /** Raw response, for payloads that are not key/value records (GPX, CSV). */
    fun raw(command: String): String {
        if (handle == 0L) return ""
        return Native.nativeCommand(handle, command)
    }

    fun command(command: String): EngineReply {
        if (handle == 0L) return EngineReply(errors = listOf("engine not initialised"))
        val raw = Native.nativeCommand(handle, command)
        return parse(raw)
    }

    private fun parse(raw: String): EngineReply {
        var cues = mutableListOf<Cue>()
        var hud: Hud = emptyMap()
        var summary: Map<String, String> = emptyMap()
        var extras: Map<String, String> = emptyMap()
        val errors = mutableListOf<String>()

        for (line in raw.lineSequence()) {
            if (line.isEmpty()) continue
            val parts = line.split('|')
            when (parts[0]) {
                "cue" -> if (parts.size >= 4) {
                    val prio = parts[2].toIntOrNull() ?: 0
                    cues.add(Cue(parts[1], prio, parts.subList(3, parts.size).joinToString("|")))
                }
                "hud" -> if (parts.size >= 2) hud = parsePairs(parts[1])
                "summary" -> if (parts.size >= 2) summary = parsePairs(parts[1])
                "extras" -> if (parts.size >= 2) extras = parsePairs(parts[1])
                "err" -> errors.add(if (parts.size >= 2) parts[1] else "unknown error")
                else -> Unit
            }
        }
        return EngineReply(cues, hud, summary, extras, errors)
    }

    private fun parsePairs(blob: String): Map<String, String> {
        val out = LinkedHashMap<String, String>()
        for (pair in blob.split(';')) {
            val i = pair.indexOf('=')
            if (i > 0) out[pair.substring(0, i)] = pair.substring(i + 1)
        }
        return out
    }

    override fun close() {
        if (handle != 0L) {
            Native.nativeFree(handle)
            handle = 0L
        }
    }
}
