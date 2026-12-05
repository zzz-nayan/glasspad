package dev.nayan.glasspad.ui.components

import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import dev.nayan.glasspad.model.ControlTransform
import dev.nayan.glasspad.model.EditableControl
import dev.nayan.glasspad.ui.theme.GlasspadColors
import kotlin.math.roundToInt

/**
 * Reusable wrapper that applies per-layout offset + scale and intercepts drags/taps
 * to reposition and select controls when layout edit mode is active.
 */
@Composable
fun EditableControlSlot(
    control: EditableControl,
    editMode: Boolean,
    selected: Boolean,
    transform: ControlTransform,
    globalAlpha: Float = 1f,
    onSelect: () -> Unit,
    onDragStart: () -> Unit = {},
    onTransformChange: (ControlTransform) -> Unit,
    modifier: Modifier = Modifier,
    content: @Composable BoxScope.() -> Unit,
) {
    val density = LocalDensity.current
    val latestTransform by rememberUpdatedState(transform)
    val latestOnSelect by rememberUpdatedState(onSelect)
    val latestOnDragStart by rememberUpdatedState(onDragStart)
    val latestOnChange by rememberUpdatedState(onTransformChange)

    val editShape = RoundedCornerShape(14.dp)
    val editHighlight = if (editMode) {
        val borderColor = if (selected) {
            GlasspadColors.SignalOrange
        } else {
            Color.White.copy(alpha = 0.28f)
        }
        Modifier
            .clip(editShape)
            .border(if (selected) 1.5.dp else 1.dp, borderColor, editShape)
    } else {
        Modifier
    }

    Box(
        modifier = modifier
            .offset {
                with(density) {
                    IntOffset(
                        transform.offsetX.dp.roundToPx(),
                        transform.offsetY.dp.roundToPx(),
                    )
                }
            }
            .graphicsLayer {
                scaleX = transform.scale
                scaleY = transform.scale
                alpha = (transform.alpha * globalAlpha).coerceIn(0.10f, 1f)
            }
            .then(editHighlight),
    ) {
        content()

        if (editMode) {
            Box(
                modifier = Modifier
                    .matchParentSize()
                    .pointerInput(control) {
                        detectTapGestures { latestOnSelect() }
                    }
                    .pointerInput(control) {
                        detectDragGestures(
                            onDragStart = {
                                latestOnSelect()
                                latestOnDragStart()
                            },
                            onDrag = { change, dragAmount ->
                                change.consume()
                                val dxDp = dragAmount.x / density.density
                                val dyDp = dragAmount.y / density.density
                                val cur = latestTransform
                                latestOnChange(
                                    cur.copy(
                                        offsetX = cur.offsetX + dxDp,
                                        offsetY = cur.offsetY + dyDp,
                                    ).clamped(),
                                )
                            },
                        )
                    },
            )
        }
    }
}
