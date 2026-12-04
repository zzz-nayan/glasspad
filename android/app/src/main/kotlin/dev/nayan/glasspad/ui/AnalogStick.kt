package dev.nayan.glasspad.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlin.math.hypot
import kotlin.math.roundToInt

@Composable
fun AnalogStick(
    size: Dp = 150.dp,
    onMove: (x: Short, y: Short) -> Unit,
) {
    var knobOffset by remember { mutableStateOf(Offset.Zero) }

    Canvas(
        modifier = Modifier
            .size(size)
            .pointerInput(Unit) {
                val radius = size.toPx() / 2f
                val maxTravel = radius * 0.72f
                val center = Offset(radius, radius)

                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false)
                    val pointerId = down.id

                    fun updateFrom(pos: Offset) {
                        val delta = pos - center
                        val dist = hypot(delta.x, delta.y)
                        val clamped = if (dist > maxTravel && dist > 0f) {
                            delta * (maxTravel / dist)
                        } else {
                            delta
                        }
                        knobOffset = clamped
                        val nx = (clamped.x / maxTravel).coerceIn(-1f, 1f)
                        val ny = (-clamped.y / maxTravel).coerceIn(-1f, 1f)
                        onMove(
                            (nx * 32767f).roundToInt().toShort(),
                            (ny * 32767f).roundToInt().toShort(),
                        )
                    }

                    updateFrom(down.position)

                    while (true) {
                        val event = awaitPointerEvent()
                        val change = event.changes.firstOrNull { it.id == pointerId } ?: break
                        if (!change.pressed) {
                            change.consume()
                            break
                        }
                        change.consume()
                        updateFrom(change.position)
                    }

                    knobOffset = Offset.Zero
                    onMove(0, 0)
                }
            },
    ) {
        val center = Offset(this.size.width / 2f, this.size.height / 2f)
        val outerRadius = this.size.minDimension / 2f - 4f

        drawCircle(
            color = Color(0xFF1A222D),
            radius = outerRadius,
            center = center,
        )
        drawCircle(
            color = Color(0xFF3A4656),
            radius = outerRadius,
            center = center,
            style = Stroke(width = 3f),
        )
        drawCircle(
            color = Color(0xFF58A6FF),
            radius = outerRadius * 0.36f,
            center = center + knobOffset,
        )
    }
}
