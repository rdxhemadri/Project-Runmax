package ai.runmax.core

/**
 * The entire native surface: three calls plus a version probe.
 *
 * Keeping one command entry point instead of dozens of typed methods is the
 * single biggest size and reliability win in a Rust-backed Android app: no
 * per-field marshalling, no signature drift between Kotlin and Rust, and all
 * behaviour stays testable with `cargo test` on a laptop.
 */
object Native {
    init {
        System.loadLibrary("runmax")
    }

    external fun nativeNew(): Long
    external fun nativeCommand(handle: Long, command: String): String
    external fun nativeFree(handle: Long)
    external fun nativeVersion(): String
}
