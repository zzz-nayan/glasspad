package dev.nayan.glasspad.ui.components

import android.view.HapticFeedbackConstants
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nayan.glasspad.ui.theme.GlasspadColors
import dev.nayan.glasspad.ui.theme.beigeLeatherSurface
import dev.nayan.glasspad.ui.theme.glassSurface
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.hypot
import kotlin.math.roundToInt

/**
 * Visible frosted-glass DS4/DualSense Touchpad area at the top-center of ControllerScreen.
 * Supports smooth X/Y swipes (0..1919 x 0..942), quick-tap click, and double-tap-hold click-drag.
 */
@Composable
fun TouchpadSurface(
    modifier: Modifier = Modifier,
    onTouchUpdate: (active: Boolean, clicked: Boolean, trackingId: Int, x: Int, y: Int) -> Unit,
    onClickButton: (Boolean) -> Unit,
) {
    var fingerPos by remember { mutableStateOf<Offset?>(null) }
    var clicking by remember { mutableStateOf(false) }
    var trackingId by remember { mutableIntStateOf(0) }

    val latestTouchUpdate by rememberUpdatedState(onTouchUpdate)
    val latestClickButton by rememberUpdatedState(onClickButton)
    val view = LocalView.current
    val scope = rememberCoroutineScope()
    val shape = RoundedCornerShape(14.dp)

    val boxModifier = if (clicking) {
        modifier.beigeLeatherSurface(shape = shape, insetStitch = true)
    } else {
        modifier.glassSurface(shape = shape, fill = GlasspadColors.GlassFillStrong, borderWidth = 1.2.dp)
    }

    Box(
        modifier = boxModifier.pointerInput(Unit) {
            val tapSlopPx = 14.dp.toPx()
            val doubleTapWindowMs = 260L
            var lastTapUpTimeMs = 0L
            var lastTapPos = Offset.Zero

            awaitEachGesture {
                val down = awaitFirstDown(requireUnconsumed = false)
                val pointerId = down.id
                val downTimeMs = System.currentTimeMillis()
                val downPos = down.position
                val id = (trackingId + 1) and 0x7F
                trackingId = id

                val isDoubleTap = (downTimeMs - lastTapUpTimeMs) <= doubleTapWindowMs &&
                    hypot(downPos.x - lastTapPos.x, downPos.y - lastTapPos.y) <= tapSlopPx * 1.8f

                if (isDoubleTap) {
                    clicking = true
                    latestClickButton(true)
                    view.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
                }

                fun toDs4Coords(pos: Offset): Pair<Int, Int> {
                    val nx = if (size.width > 0) (pos.x / size.width.toFloat()).coerceIn(0f, 1f) else 0.5f
                    val ny = if (size.height > 0) (pos.y / size.height.toFloat()).coerceIn(0f, 1f) else 0.5f
                    return (nx * 1919f).roundToInt() to (ny * 942f).roundToInt()
                }

                fingerPos = downPos
                val (sx, sy) = toDs4Coords(downPos)
                latestTouchUpdate(true, isDoubleTap, id, sx, sy)

                var maxMove = 0f
                while (true) {
                    val event = awaitPointerEvent()
                    val change = event.changes.firstOrNull { it.id == pointerId } ?: break
                    if (!change.pressed) {
                        change.consume()
                        break
                    }
                    change.consume()
                    val moveDist = hypot(change.position.x - downPos.x, change.position.y - downPos.y)
                    if (moveDist > maxMove) maxMove = moveDist
                    fingerPos = change.position
                    val (mx, my) = toDs4Coords(change.position)
                    latestTouchUpdate(true, clicking, id, mx, my)
                }

                val upTimeMs = System.currentTimeMillis()
                val (ex, ey) = toDs4Coords(fingerPos ?: downPos)
                fingerPos = null

                if (isDoubleTap) {
                    clicking = false
                    latestClickButton(false)
                    latestTouchUpdate(false, false, id, ex, ey)
                    lastTapUpTimeMs = 0L
                } else if (maxMove <= tapSlopPx && (upTimeMs - downTimeMs) <= 190L) {
                    lastTapUpTimeMs = upTimeMs
                    lastTapPos = downPos
                    // Quick tap -> crisp Touchpad Click pulse
                    clicking = true
                    latestClickButton(true)
                    latestTouchUpdate(false, true, id, ex, ey)
                    view.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
                    scope.launch {
                        delay(90L)
                        clicking = false
                        latestClickButton(false)
                        latestTouchUpdate(false, false, id, ex, ey)
                    }
                } else {
                    lastTapUpTimeMs = 0L
                    latestTouchUpdate(false, false, id, ex, ey)
                }
            }
        },
    ) {
        Canvas(modifier = Modifier.fillMaxSize()) {
            // Subtle tactile dot grid inside touchpad so it stands out cleanly
            val step = 12.dp.toPx()
            val dotColor = if (clicking) {
                GlasspadColors.LeatherInk.copy(alpha = 0.16f)
            } else {
                GlasspadColors.LeatherBase.copy(alpha = 0.14f)
            }
            var y = step
            while (y < size.height - step * 0.4f) {
                var x = step
                while (x < size.width - step * 0.4f) {
                    drawCircle(dotColor, radius = 1.dp.toPx(), center = Offset(x, y))
                    x += step
                }
                y += step
            }

            // Live touch reticle
            fingerPos?.let { pos ->
                val ringColor = if (clicking) GlasspadColors.LeatherInk else GlasspadColors.SignalOrange
                drawCircle(
                    color = ringColor.copy(alpha = 0.25f),
                    radius = 18.dp.toPx(),
                    center = pos,
                )
                drawCircle(
                    color = ringColor,
                    radius = 12.dp.toPx(),
                    center = pos,
                    style = Stroke(width = 1.5.dp.toPx()),
                )
                drawCircle(
                    color = ringColor,
                    radius = 3.dp.toPx(),
                    center = pos,
                )
            }
        }

        Text(
            text = if (clicking) "CLICK" else "TOUCHPAD",
            color = if (clicking) GlasspadColors.LeatherInk else GlasspadColors.TextMuted.copy(alpha = 0.85f),
            fontFamily = FontFamily.Monospace,
            fontSize = 9.sp,
            letterSpacing = 1.2.sp,
            modifier = Modifier
                .align(Alignment.BottomCenter)
                .padding(bottom = 5.dp),
        )
    }
}
