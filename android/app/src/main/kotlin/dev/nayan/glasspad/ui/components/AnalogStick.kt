package dev.nayan.glasspad.ui.components

import android.view.HapticFeedbackConstants
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nayan.glasspad.ui.theme.GlasspadColors
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.hypot
import kotlin.math.roundToInt

/**
 * Multi-touch analog thumbstick with radial inner deadzone and accidental-proof
 * double-tap (or double-tap & hold) L3/R3 click support.
 */
@Composable
fun AnalogStick(
    size: Dp = 148.dp,
    deadzone: Float = 0.07f,
    showGripDots: Boolean = true,
    onMove: (x: Short, y: Short) -> Unit,
    onClickChange: (Boolean) -> Unit = {},
) {
    var knobOffset by remember { mutableStateOf(Offset.Zero) }
    var active by remember { mutableStateOf(false) }
    var stickClicked by remember { mutableStateOf(false) }

    val latestOnMove by rememberUpdatedState(onMove)
    val latestOnClick by rememberUpdatedState(onClickChange)
    val view = LocalView.current
    val scope = rememberCoroutineScope()

    Canvas(
        modifier = Modifier
            .size(size)
            .pointerInput(size, deadzone) {
                val radius = size.toPx() / 2f
                val maxTravel = radius * 0.68f
                val center = Offset(radius, radius)
                val doubleTapWindowMs = 260L
                val tapSlopPx = 18.dp.toPx()

                var lastTapUpTimeMs = 0L
                var lastTapPos = Offset.Zero

                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false)
                    val pointerId = down.id
                    val downTimeMs = System.currentTimeMillis()
                    val downPos = down.position
                    active = true

                    // Engage L3/R3 only on a deliberate second tap close to the first tap
                    val isDoubleTap = (downTimeMs - lastTapUpTimeMs) <= doubleTapWindowMs &&
                        hypot(downPos.x - lastTapPos.x, downPos.y - lastTapPos.y) <= tapSlopPx * 1.6f

                    if (isDoubleTap) {
                        stickClicked = true
                        latestOnClick(true)
                        view.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
                    }

                    fun updateFrom(pos: Offset) {
                        val delta = pos - center
                        val dist = hypot(delta.x, delta.y)
                        val clamped = if (dist > maxTravel && dist > 0f) {
                            delta * (maxTravel / dist)
                        } else {
                            delta
                        }
                        knobOffset = clamped

                        val rawMag = (dist / maxTravel).coerceIn(0f, 1f)
                        if (rawMag <= deadzone || dist == 0f) {
                            latestOnMove(0, 0)
                            return
                        }
                        val scaled = ((rawMag - deadzone) / (1f - deadzone)).coerceIn(0f, 1f)
                        val nx = (delta.x / dist) * scaled
                        val ny = (-delta.y / dist) * scaled
                        latestOnMove(
                            (nx * 32767f).roundToInt().coerceIn(-32768, 32767).toShort(),
                            (ny * 32767f).roundToInt().coerceIn(-32768, 32767).toShort(),
                        )
                    }

                    updateFrom(down.position)
                    var maxMoveFromDown = 0f

                    while (true) {
                        val event = awaitPointerEvent()
                        val change = event.changes.firstOrNull { it.id == pointerId } ?: break
                        if (!change.pressed) {
                            change.consume()
                            break
                        }
                        change.consume()
                        val moveDist = hypot(change.position.x - downPos.x, change.position.y - downPos.y)
                        if (moveDist > maxMoveFromDown) maxMoveFromDown = moveDist
                        updateFrom(change.position)
                    }

                    val upTimeMs = System.currentTimeMillis()
                    if (!isDoubleTap && maxMoveFromDown <= tapSlopPx && (upTimeMs - downTimeMs) <= 220L) {
                        lastTapUpTimeMs = upTimeMs
                        lastTapPos = downPos
                    } else {
                        lastTapUpTimeMs = 0L
                    }

                    if (isDoubleTap) {
                        val heldMs = upTimeMs - downTimeMs
                        if (heldMs < 90L) {
                            scope.launch {
                                delay(90L - heldMs)
                                stickClicked = false
                                latestOnClick(false)
                            }
                        } else {
                            stickClicked = false
                            latestOnClick(false)
                        }
                    }

                    active = false
                    knobOffset = Offset.Zero
                    latestOnMove(0, 0)
                }
            },
    ) {
        val center = Offset(this.size.width / 2f, this.size.height / 2f)
        val outerRadius = this.size.minDimension / 2f - 4f
        val knobCenter = center + knobOffset
        val knobRadius = outerRadius * 0.42f

        // Frosted glass outer socket
        drawCircle(
            brush = Brush.radialGradient(
                colors = listOf(
                    Color(0x18FFFFFF),
                    Color(0x09FFFFFF),
                ),
                center = center,
                radius = outerRadius,
            ),
            radius = outerRadius,
            center = center,
        )
        drawCircle(
            brush = Brush.verticalGradient(
                colors = listOf(
                    when {
                        stickClicked -> GlasspadColors.SignalOrange
                        active -> GlasspadColors.LeatherBase.copy(alpha = 0.65f)
                        else -> GlasspadColors.GlassBorderTop
                    },
                    if (stickClicked) GlasspadColors.SignalOrange.copy(alpha = 0.45f) else GlasspadColors.GlassBorderBottom,
                ),
            ),
            radius = outerRadius,
            center = center,
            style = Stroke(width = if (stickClicked) 2.2.dp.toPx() else 1.6.dp.toPx()),
        )

        // Inner concave ring
        drawCircle(
            color = Color(0x14000000),
            radius = outerRadius * 0.62f,
            center = center,
            style = Stroke(width = 1.dp.toPx()),
        )

        // Tactile thumbstick cap
        val capGradient = when {
            stickClicked -> listOf(GlasspadColors.SignalOrange, Color(0xFFD63F12))
            active -> listOf(GlasspadColors.LeatherBase, GlasspadColors.LeatherShadow)
            else -> listOf(Color(0xFF42454B), Color(0xFF282A2E))
        }
        drawCircle(
            brush = Brush.verticalGradient(colors = capGradient),
            radius = knobRadius,
            center = knobCenter,
        )
        drawCircle(
            color = if (active || stickClicked) Color.White.copy(alpha = 0.6f) else Color.White.copy(alpha = 0.16f),
            radius = knobRadius,
            center = knobCenter,
            style = Stroke(width = 1.2.dp.toPx()),
        )

        if (showGripDots) {
            val dotDist = knobRadius * 0.55f
            val dotColor = if (active && !stickClicked) {
                GlasspadColors.LeatherInk.copy(alpha = 0.45f)
            } else {
                Color.Black.copy(alpha = 0.45f)
            }
            val dotRadius = 1.8.dp.toPx()
            drawCircle(dotColor, dotRadius, knobCenter + Offset(0f, -dotDist))
            drawCircle(dotColor, dotRadius, knobCenter + Offset(0f, dotDist))
            drawCircle(dotColor, dotRadius, knobCenter + Offset(-dotDist, 0f))
            drawCircle(dotColor, dotRadius, knobCenter + Offset(dotDist, 0f))
        }
    }
}
