package dev.nayan.glasspad.ui.components

import android.view.HapticFeedbackConstants
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.sp
import dev.nayan.glasspad.ui.theme.GlasspadColors
import dev.nayan.glasspad.ui.theme.beigeLeatherSurface
import dev.nayan.glasspad.ui.theme.glassSurface

@Composable
fun MultiTouchButton(
    shape: Shape,
    modifier: Modifier = Modifier,
    useLeatherWhenPressed: Boolean = true,
    onPressedChange: (Boolean) -> Unit,
    content: @Composable BoxScope.(pressed: Boolean) -> Unit,
) {
    var pressed by remember { mutableStateOf(false) }
    val latestCallback by rememberUpdatedState(onPressedChange)
    val view = LocalView.current

    val surfaceModifier = if (pressed && useLeatherWhenPressed) {
        Modifier.beigeLeatherSurface(shape = shape)
    } else if (pressed) {
        Modifier.glassSurface(shape = shape, fill = GlasspadColors.GlassFillStrong)
    } else {
        Modifier.glassSurface(shape = shape, fill = GlasspadColors.GlassFill)
    }

    Box(
        contentAlignment = Alignment.Center,
        modifier = modifier
            .then(surfaceModifier)
            .pointerInput(Unit) {
                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false)
                    val pointerId = down.id
                    pressed = true
                    view.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
                    latestCallback(true)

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
                    latestCallback(false)
                }
            },
    ) {
        content(pressed)
    }
}

@Composable
fun MultiTouchLabelButton(
    label: String,
    shape: Shape,
    modifier: Modifier = Modifier,
    fontSize: TextUnit = 11.sp,
    onPressedChange: (Boolean) -> Unit,
) {
    MultiTouchButton(
        shape = shape,
        modifier = modifier,
        onPressedChange = onPressedChange,
    ) { pressed ->
        Text(
            text = label,
            color = if (pressed) GlasspadColors.LeatherInk else GlasspadColors.TextPrimary,
            fontFamily = FontFamily.Monospace,
            fontSize = fontSize,
            fontWeight = FontWeight.SemiBold,
        )
    }
}
