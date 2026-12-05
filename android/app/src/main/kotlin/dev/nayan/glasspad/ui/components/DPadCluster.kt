package dev.nayan.glasspad.ui.components

import android.view.HapticFeedbackConstants
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nayan.glasspad.model.GamepadState
import dev.nayan.glasspad.ui.theme.GlasspadColors
import kotlin.math.PI
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.sin

private data class DpadQuadrant(
    val mask: Int,
    val centerAngleDeg: Float,
)

private val DpadQuadrants = listOf(
    DpadQuadrant(GamepadState.DPAD_UP, -90f),
    DpadQuadrant(GamepadState.DPAD_RIGHT, 0f),
    DpadQuadrant(GamepadState.DPAD_DOWN, 90f),
    DpadQuadrant(GamepadState.DPAD_LEFT, 180f),
)

@Composable
fun DPadCluster(
    size: Dp = 138.dp,
    onButtonChange: (mask: Int, pressed: Boolean) -> Unit,
) {
    var activeMask by remember { mutableIntStateOf(0) }
    val latestCallback by rememberUpdatedState(onButtonChange)
    val view = LocalView.current

    fun updateMask(nextMask: Int) {
        if (nextMask == activeMask) return
        val prev = activeMask
        activeMask = nextMask
        val changed = prev xor nextMask
        val dirs = listOf(
            GamepadState.DPAD_UP,
            GamepadState.DPAD_RIGHT,
            GamepadState.DPAD_DOWN,
            GamepadState.DPAD_LEFT,
        )
        for (dir in dirs) {
            if ((changed and dir) != 0) {
                latestCallback(dir, (nextMask and dir) != 0)
            }
        }
        if (nextMask != 0 && (nextMask and prev.inv()) != 0) {
            view.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
        }
    }

    Box(
        contentAlignment = Alignment.Center,
        modifier = Modifier
            .size(size)
            .pointerInput(Unit) {
                val center = Offset(this.size.width / 2f, this.size.height / 2f)
                val outerR = this.size.width / 2f
                val minHitR = outerR * 0.22f
                awaitEachGesture {
                    while (true) {
                        val event = awaitPointerEvent()
                        var nextMask = 0
                        for (change in event.changes) {
                            if (change.pressed) {
                                val dx = change.position.x - center.x
                                val dy = change.position.y - center.y
                                if (hypot(dx, dy) >= minHitR) {
                                    nextMask = nextMask or angleToDpadMask(dx, dy)
                                }
                            }
                        }
                        updateMask(nextMask)
                        if (event.changes.none { it.pressed }) {
                            break
                        }
                    }
                    updateMask(0)
                }
            },
    ) {
        Canvas(modifier = Modifier.fillMaxSize()) {
            val w = this.size.width
            val cx = w / 2f
            val cy = this.size.height / 2f
            val outerR = w * 0.485f
            val innerR = w * 0.165f
            val sweepDeg = 90f
            val halfSweep = sweepDeg / 2f

            // Subtle outer ring base
            drawCircle(
                color = Color(0x0BFFFFFF),
                radius = outerR,
                center = Offset(cx, cy),
            )
            // Empty center cutout
            drawCircle(
                color = GlasspadColors.Charcoal,
                radius = innerR * 0.85f,
                center = Offset(cx, cy),
            )

            val outerRect = Rect(cx - outerR, cy - outerR, cx + outerR, cy + outerR)
            val innerRect = Rect(cx - innerR, cy - innerR, cx + innerR, cy + innerR)

            // Draw idle wedges first, then pressed wedges on top so active highlights stay crisp
            val orderedQuads = DpadQuadrants.sortedBy { if ((activeMask and it.mask) != 0) 1 else 0 }
            for (quad in orderedQuads) {
                val pressed = (activeMask and quad.mask) != 0
                val startDeg = quad.centerAngleDeg - halfSweep
                val endDeg = quad.centerAngleDeg + halfSweep
                val startRad = startDeg * (PI.toFloat() / 180f)
                val endRad = endDeg * (PI.toFloat() / 180f)

                val wedgePath = Path().apply {
                    moveTo(cx + innerR * cos(startRad), cy + innerR * sin(startRad))
                    lineTo(cx + outerR * cos(startRad), cy + outerR * sin(startRad))
                    arcTo(outerRect, startDeg, sweepDeg, false)
                    lineTo(cx + innerR * cos(endRad), cy + innerR * sin(endRad))
                    arcTo(innerRect, endDeg, -sweepDeg, false)
                    close()
                }

                drawPath(
                    path = wedgePath,
                    color = if (pressed) GlasspadColors.LeatherBase else GlasspadColors.GlassFill,
                )
                drawPath(
                    path = wedgePath,
                    color = if (pressed) Color.White.copy(alpha = 0.7f) else GlasspadColors.GlassBorderTop,
                    style = Stroke(width = 1.2.dp.toPx(), join = StrokeJoin.Round),
                )

                // Directional chevron inside the wedge
                val midRad = quad.centerAngleDeg * (PI.toFloat() / 180f)
                val midR = (innerR + outerR) * 0.52f
                val tipR = midR + w * 0.055f
                val baseR = midR - w * 0.035f
                val wingSpread = 0.16f

                val tip = Offset(cx + tipR * cos(midRad), cy + tipR * sin(midRad))
                val leftWing = Offset(
                    cx + baseR * cos(midRad - wingSpread),
                    cy + baseR * sin(midRad - wingSpread),
                )
                val rightWing = Offset(
                    cx + baseR * cos(midRad + wingSpread),
                    cy + baseR * sin(midRad + wingSpread),
                )

                val glyphPath = Path().apply {
                    moveTo(leftWing.x, leftWing.y)
                    lineTo(tip.x, tip.y)
                    lineTo(rightWing.x, rightWing.y)
                }
                drawPath(
                    path = glyphPath,
                    color = if (pressed) GlasspadColors.LeatherInk else GlasspadColors.TextPrimary,
                    style = Stroke(
                        width = 2.2.dp.toPx(),
                        cap = StrokeCap.Round,
                        join = StrokeJoin.Round,
                    ),
                )
            }
        }
    }
}

private fun angleToDpadMask(dx: Float, dy: Float): Int {
    val deg = ((atan2(dy, dx) * 180f / PI.toFloat()) + 360f) % 360f
    // 0 = right, 90 = down, 180 = left, 270 = up; 16-deg diagonal blend zones around 45/135/225/315
    return when {
        deg >= 330f || deg < 30f -> GamepadState.DPAD_RIGHT
        deg < 60f -> GamepadState.DPAD_RIGHT or GamepadState.DPAD_DOWN
        deg < 120f -> GamepadState.DPAD_DOWN
        deg < 150f -> GamepadState.DPAD_DOWN or GamepadState.DPAD_LEFT
        deg < 210f -> GamepadState.DPAD_LEFT
        deg < 240f -> GamepadState.DPAD_LEFT or GamepadState.DPAD_UP
        deg < 300f -> GamepadState.DPAD_UP
        else -> GamepadState.DPAD_UP or GamepadState.DPAD_RIGHT
    }
}
