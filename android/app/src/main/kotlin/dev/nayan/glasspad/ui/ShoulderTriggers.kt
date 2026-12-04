package dev.nayan.glasspad.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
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
fun ShoulderTriggers(
    onButtonChange: (mask: Int, pressed: Boolean) -> Unit,
    onTriggerChange: (isLeft: Boolean, value: Int) -> Unit,
) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            ShoulderButton("L2") { onTriggerChange(true, if (it) 255 else 0) }
            ShoulderButton("LB") { onButtonChange(GamepadState.LB, it) }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            ShoulderButton("RB") { onButtonChange(GamepadState.RB, it) }
            ShoulderButton("R2") { onTriggerChange(false, if (it) 255 else 0) }
        }
    }
}

@Composable
private fun ShoulderButton(
    label: String,
    onPressedChange: (Boolean) -> Unit,
) {
    var pressed by remember { mutableStateOf(false) }

    Box(
        contentAlignment = Alignment.Center,
        modifier = Modifier
            .width(84.dp)
            .height(40.dp)
            .clip(RoundedCornerShape(10.dp))
            .background(if (pressed) Color(0xFF284B7A) else Color(0xFF1A222D))
            .border(1.dp, Color(0xFF3A4656), RoundedCornerShape(10.dp))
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
            color = Color.White,
            fontSize = 14.sp,
            fontWeight = FontWeight.SemiBold,
        )
    }
}
