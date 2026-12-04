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
import dev.nayan.glasspad.net.SocketTransport
import dev.nayan.glasspad.ui.ControllerScreen

class MainActivity : ComponentActivity() {
    private lateinit var haptics: HapticsEngine
    private lateinit var transport: SocketTransport

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()

        WindowCompat.getInsetsController(window, window.decorView).apply {
            systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            hide(WindowInsetsCompat.Type.systemBars())
        }

        haptics = HapticsEngine(this)
        transport = SocketTransport { large, small ->
            haptics.applyRumble(large, small)
        }

        setContent {
            MaterialTheme(colorScheme = darkColorScheme()) {
                ControllerScreen(transport = transport)
            }
        }
    }

    override fun onDestroy() {
        super.onDestroy()
        transport.stop()
    }
}
