package ai.runmax

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioManager
import android.media.ToneGenerator
import android.os.Build
import android.os.Bundle
import android.speech.tts.TextToSpeech
import android.speech.tts.UtteranceProgressListener
import android.util.Log
import ai.runmax.core.Cue
import java.util.Locale

/**
 * Voice output.
 *
 * Three details make this usable in the real world rather than a demo:
 *
 * * Audio attributes are `USAGE_ASSISTANCE_NAVIGATION_GUIDANCE`, so cues duck
 *   music and podcasts instead of fighting them.
 * * `QUEUE_ADD` keeps a cue from cutting off the previous one mid-word; the
 *   engine already rate-limits, so the queue stays short.
 * * Cues are spoken by short utterance ids and flushed on stop, so a finished
 *   run does not keep talking in the locker room.
 */
class Speech(context: Context) {

    private val tones = ToneGenerator(AudioManager.STREAM_MUSIC, 80)
    private var ready = false
    private var pending: String? = null

    private val tts = TextToSpeech(context.applicationContext) { status ->
        if (status == TextToSpeech.SUCCESS) {
            ready = true
            pending?.let { speakNow(it) }
            pending = null
        } else {
            Log.w(TAG, "TTS unavailable: $status")
        }
    }

    init {
        tts.language = Locale.getDefault()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.LOLLIPOP) {
            tts.setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_ASSISTANCE_NAVIGATION_GUIDANCE)
                    .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
                    .build(),
            )
        }
        tts.setOnUtteranceProgressListener(object : UtteranceProgressListener() {
            override fun onStart(utteranceId: String?) = Unit
            override fun onDone(utteranceId: String?) = Unit
            @Deprecated("Deprecated in Java")
            override fun onError(utteranceId: String?) {
                Log.w(TAG, "utterance error $utteranceId")
            }
        })
    }

    fun announce(cue: Cue) {
        when {
            cue.isTone -> beep(short = true)
            cue.beepFirst -> {
                beep(short = true)
                speak(cue.text, delayMs = 180)
            }
            else -> speak(cue.text)
        }
    }

    fun speak(text: String, delayMs: Long = 0) {
        if (delayMs > 0) {
            android.os.Handler(android.os.Looper.getMainLooper()).postDelayed(
                { speakNow(text) }, delayMs,
            )
        } else {
            speakNow(text)
        }
    }

    private fun speakNow(text: String) {
        if (!ready) {
            pending = text
            return
        }
        val params = Bundle().apply {
            putFloat(TextToSpeech.Engine.KEY_PARAM_VOLUME, 1.0f)
        }
        val id = "runmax-${System.nanoTime()}"
        tts.speak(text, TextToSpeech.QUEUE_ADD, params, id)
    }

    private fun beep(short: Boolean) {
        try {
            tones.startTone(
                if (short) ToneGenerator.TONE_PROP_BEEP else ToneGenerator.TONE_PROP_BEEP2,
                120,
            )
        } catch (e: RuntimeException) {
            Log.w(TAG, "tone failed", e)
        }
    }

    fun stop() {
        tts.stop()
        pending = null
    }

    fun shutdown() {
        tts.stop()
        tts.shutdown()
        tones.release()
    }

    private companion object {
        const val TAG = "RunmaxSpeech"
    }
}
