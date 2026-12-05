package dev.nayan.glasspad

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import dev.nayan.glasspad.input.HapticsEngine
import dev.nayan.glasspad.net.ControllerSession
import dev.nayan.glasspad.storage.SettingsStore
import dev.nayan.glasspad.ui.GlasspadApp

class MainActivity : ComponentActivity() {
    private lateinit var haptics: HapticsEngine
    private lateinit var session: ControllerSession

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()

        WindowCompat.getInsetsController(window, window.decorView).apply {
            systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            isAppearanceLightStatusBars = false
            isAppearanceLightNavigationBars = false
        }

        haptics = HapticsEngine(this)
        session = ControllerSession(this, SettingsStore(this)) { large, small ->
            if (session.hapticsEnabled) {
                haptics.applyRumble(large, small)
            } else {
                haptics.applyRumble(0, 0)
            }
        }

        setContent {
            MaterialTheme(colorScheme = darkColorScheme()) {
                GlasspadApp(session = session)
            }
        }
    }

    override fun onDestroy() {
        super.onDestroy()
        session.disconnect()
    }
}
