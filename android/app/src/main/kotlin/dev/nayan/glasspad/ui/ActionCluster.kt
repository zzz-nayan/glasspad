package dev.nayan.glasspad.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nayan.glasspad.model.GamepadState

@Composable
fun ActionCluster(
    onButtonChange: (mask: Int, pressed: Boolean) -> Unit,
) {
    Column(
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        PadButton("Y", Color(0xFFE3B341)) { onButtonChange(GamepadState.Y, it) }
        Row(horizontalArrangement = Arrangement.spacedBy(24.dp)) {
            PadButton("X", Color(0xFF58A6FF)) { onButtonChange(GamepadState.X, it) }
            PadButton("B", Color(0xFFF85149)) { onButtonChange(GamepadState.B, it) }
        }
        PadButton("A", Color(0xFF3FB950)) { onButtonChange(GamepadState.A, it) }
    }
}

@Composable
fun PadButton(
    label: String,
    accent: Color,
    onPressedChange: (Boolean) -> Unit,
) {
    var pressed by remember { mutableStateOf(false) }

    Box(
        contentAlignment = Alignment.Center,
        modifier = Modifier
            .size(56.dp)
            .clip(CircleShape)
            .background(if (pressed) accent.copy(alpha = 0.35f) else Color(0xFF1A222D))
            .border(2.dp, if (pressed) accent else Color(0xFF3A4656), CircleShape)
            .pointerInput(Unit) {
                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false)
                    val pointerId = down.id
                    pressed = true
                    onPressedChange(true)

                    while (true) {
                        val event = awaitPointerEvent()
                        val change = event.changes.firstOrNull { it.id == pointerId } ?: break
                        if (!change.pressed) {
                            change.consume()
                            break
                        }
                        change.consume()
                    }

                    pressed = false
                    onPressedChange(false)
                }
            },
    ) {
        Text(
            text = label,
            color = if (pressed) Color.White else accent,
            fontSize = 18.sp,
            fontWeight = FontWeight.Bold,
        )
    }
}
