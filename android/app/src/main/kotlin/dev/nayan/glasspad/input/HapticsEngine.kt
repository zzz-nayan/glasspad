package dev.nayan.glasspad.input

import android.content.Context
import android.os.Build
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import kotlin.math.max

class HapticsEngine(context: Context) {
    private val vibrator: Vibrator? = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        val mgr = context.getSystemService(Context.VIBRATOR_MANAGER_SERVICE) as? VibratorManager
        mgr?.defaultVibrator
    } else {
        @Suppress("DEPRECATION")
        context.getSystemService(Context.VIBRATOR_SERVICE) as? Vibrator
    }

    fun applyRumble(largeMotor: Int, smallMotor: Int) {
        val vib = vibrator ?: return
        if (!vib.hasVibrator()) return

        val intensity = max(largeMotor, smallMotor).coerceIn(0, 255)
        if (intensity == 0) {
            vib.cancel()
            return
        }

        val effect = VibrationEffect.createOneShot(60L, intensity)
        vib.vibrate(effect)
    }
}
