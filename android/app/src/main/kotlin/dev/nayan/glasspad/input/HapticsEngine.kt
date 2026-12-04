package dev.nayan.glasspad.input

import android.content.Context
import android.media.AudioAttributes
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.VibrationAttributes
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import kotlin.math.abs
import kotlin.math.max

class HapticsEngine(context: Context) {
    private val vibrator: Vibrator? = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        val mgr = context.getSystemService(Context.VIBRATOR_MANAGER_SERVICE) as? VibratorManager
        mgr?.defaultVibrator
    } else {
        @Suppress("DEPRECATION")
        context.getSystemService(Context.VIBRATOR_SERVICE) as? Vibrator
    }

    private val handler = Handler(Looper.getMainLooper())
    private val lock = Any()
    private var lastIntensity: Int = 0

    private val stopTimeout = Runnable {
        synchronized(lock) {
            lastIntensity = 0
            vibrator?.cancel()
        }
    }

    fun applyRumble(largeMotor: Int, smallMotor: Int) {
        val vib = vibrator ?: return
        if (!vib.hasVibrator()) return

        val raw = max(largeMotor, smallMotor).coerceIn(0, 255)
        synchronized(lock) {
            handler.removeCallbacks(stopTimeout)

            if (raw == 0) {
                if (lastIntensity != 0) {
                    lastIntensity = 0
                    vib.cancel()
                }
                return
            }

            // Lift very light rumble above motor dead-floor so phone haptics remain perceptible
            val intensity = max(raw, 48).coerceIn(1, 255)
            val delta = abs(intensity - lastIntensity)
            if (lastIntensity > 0 && delta < 12) {
                handler.postDelayed(stopTimeout, 500L)
                return
            }
            lastIntensity = intensity

            val amp = if (vib.hasAmplitudeControl()) intensity else VibrationEffect.DEFAULT_AMPLITUDE
            val effect = VibrationEffect.createWaveform(
                longArrayOf(0L, 450L),
                intArrayOf(0, amp),
                0,
            )

            vibrateWithGameUsage(vib, effect)
            handler.postDelayed(stopTimeout, 500L)
        }
    }

    private fun vibrateWithGameUsage(vib: Vibrator, effect: VibrationEffect) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            val attrs = VibrationAttributes.Builder()
                .setUsage(VibrationAttributes.USAGE_MEDIA)
                .build()
            vib.vibrate(effect, attrs)
        } else {
            @Suppress("DEPRECATION")
            val audioAttrs = AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_GAME)
                .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                .build()
            @Suppress("DEPRECATION")
            vib.vibrate(effect, audioAttrs)
        }
    }
}
