package dev.nayan.glasspad.ui.components

import android.view.HapticFeedbackConstants
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nayan.glasspad.model.ControlTransform
import dev.nayan.glasspad.model.ControllerLayoutSpec
import dev.nayan.glasspad.model.CustomLayoutConfig
import dev.nayan.glasspad.model.EditableControl
import dev.nayan.glasspad.model.GamepadState
import dev.nayan.glasspad.net.ControllerSession
import dev.nayan.glasspad.ui.icons.ArrowVectorIcon
import dev.nayan.glasspad.ui.icons.GamepadVectorIcon
import dev.nayan.glasspad.ui.icons.TuneVectorIcon
import dev.nayan.glasspad.ui.theme.GlasspadColors
import dev.nayan.glasspad.ui.theme.beigeLeatherSurface
import dev.nayan.glasspad.ui.theme.glassSurface
import kotlin.math.pow
import kotlin.math.roundToInt

@Composable
fun ShoulderTriggers(
    layout: ControllerLayoutSpec,
    session: ControllerSession,
    editMode: Boolean,
    selectedControl: EditableControl?,
    customConfig: CustomLayoutConfig,
    onSelectControl: (EditableControl) -> Unit,
    onDragStart: () -> Unit,
    onTransformChange: (EditableControl, ControlTransform) -> Unit,
    onToggleEditMode: () -> Unit,
    onButtonChange: (mask: Int, pressed: Boolean) -> Unit,
    onTriggerChange: (isLeft: Boolean, value: Int) -> Unit,
    onBackHome: () -> Unit,
) {
    val pillShape = RoundedCornerShape(10.dp)
    var ltVal by remember { mutableIntStateOf(0) }
    var rtVal by remember { mutableIntStateOf(0) }

    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.Top,
    ) {
        // Left shoulder + analog trigger
        EditableControlSlot(
            control = EditableControl.LEFT_SHOULDERS,
            editMode = editMode,
            selected = selectedControl == EditableControl.LEFT_SHOULDERS,
            transform = customConfig.of(EditableControl.LEFT_SHOULDERS),
            globalAlpha = session.buttonOpacity,
            onSelect = { onSelectControl(EditableControl.LEFT_SHOULDERS) },
            onDragStart = onDragStart,
            onTransformChange = { onTransformChange(EditableControl.LEFT_SHOULDERS, it) },
        ) {
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Row(
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    MultiTouchLabelButton(
                        label = layout.leftBumperLabel,
                        shape = pillShape,
                        modifier = Modifier.width(68.dp).height(34.dp),
                        onPressedChange = { onButtonChange(GamepadState.LB, it) },
                    )
                    AnalogTriggerControl(
                        label = layout.leftTriggerLabel,
                        tensionEnabled = session.triggerTensionEnabled,
                        fillFromRight = false,
                        modifier = Modifier.width(108.dp).height(34.dp),
                    ) { v ->
                        ltVal = v
                        onTriggerChange(true, v)
                    }
                }
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    modifier = Modifier.padding(start = 4.dp),
                ) {
                    Box(
                        modifier = Modifier
                            .width(24.dp)
                            .height(3.dp)
                            .clip(CircleShape)
                            .background(if (ltVal > 0) GlasspadColors.SignalOrange else GlasspadColors.TextSubtle),
                    )
                    Text(
                        text = ltVal.toString().padStart(3, '0'),
                        color = GlasspadColors.TextMuted,
                        fontFamily = FontFamily.Monospace,
                        fontSize = 10.sp,
                    )
                }
            }
        }

        // Center Glasspad telemetry + trigger tension pill
        Column(
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Row(
                modifier = Modifier
                    .glassSurface(RoundedCornerShape(50), fill = GlasspadColors.GlassFillStrong)
                    .padding(horizontal = 10.dp, vertical = 5.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Box(
                    contentAlignment = Alignment.Center,
                    modifier = Modifier
                        .size(22.dp)
                        .clip(CircleShape)
                        .clickable(onClick = onBackHome),
                ) {
                    ArrowVectorIcon(color = GlasspadColors.TextMuted, pointLeft = true, size = 14.dp)
                }

                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    modifier = Modifier
                        .clip(RoundedCornerShape(50))
                        .clickable {
                            if (session.isConnected) session.disconnect() else session.connect()
                        }
                        .padding(horizontal = 4.dp),
                ) {
                    GamepadVectorIcon(color = GlasspadColors.TextPrimary, size = 15.dp)
                    Text(
                        text = "GLASSPAD",
                        color = GlasspadColors.TextPrimary,
                        fontFamily = FontFamily.Monospace,
                        fontSize = 11.sp,
                        fontWeight = FontWeight.SemiBold,
                        letterSpacing = 1.sp,
                    )
                }

                Box(
                    modifier = Modifier
                        .size(6.dp)
                        .clip(CircleShape)
                        .background(if (session.isConnected) GlasspadColors.SignalOrange else GlasspadColors.TextSubtle),
                )

                Box(
                    contentAlignment = Alignment.Center,
                    modifier = Modifier
                        .size(22.dp)
                        .clip(CircleShape)
                        .clickable(onClick = onToggleEditMode),
                ) {
                    TuneVectorIcon(
                        color = if (editMode) GlasspadColors.SignalOrange else GlasspadColors.TextMuted,
                        size = 13.dp,
                    )
                }
            }

            Row(
                horizontalArrangement = Arrangement.spacedBy(10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = if (session.isConnected) "ONLINE" else "TAP TO CONNECT",
                    color = GlasspadColors.TextMuted,
                    fontFamily = FontFamily.Monospace,
                    fontSize = 9.sp,
                    modifier = Modifier
                        .clip(RoundedCornerShape(50))
                        .clickable {
                            if (session.isConnected) session.disconnect() else session.connect()
                        }
                        .padding(horizontal = 4.dp),
                )
            }
        }

        // Right shoulder + analog trigger
        EditableControlSlot(
            control = EditableControl.RIGHT_SHOULDERS,
            editMode = editMode,
            selected = selectedControl == EditableControl.RIGHT_SHOULDERS,
            transform = customConfig.of(EditableControl.RIGHT_SHOULDERS),
            globalAlpha = session.buttonOpacity,
            onSelect = { onSelectControl(EditableControl.RIGHT_SHOULDERS) },
            onDragStart = onDragStart,
            onTransformChange = { onTransformChange(EditableControl.RIGHT_SHOULDERS, it) },
        ) {
            Column(
                horizontalAlignment = Alignment.End,
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Row(
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    AnalogTriggerControl(
                        label = layout.rightTriggerLabel,
                        tensionEnabled = session.triggerTensionEnabled,
                        fillFromRight = true,
                        modifier = Modifier.width(108.dp).height(34.dp),
                    ) { v ->
                        rtVal = v
                        onTriggerChange(false, v)
                    }
                    MultiTouchLabelButton(
                        label = layout.rightBumperLabel,
                        shape = pillShape,
                        modifier = Modifier.width(68.dp).height(34.dp),
                        onPressedChange = { onButtonChange(GamepadState.RB, it) },
                    )
                }
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    modifier = Modifier.padding(end = 4.dp),
                ) {
                    Text(
                        text = rtVal.toString().padStart(3, '0'),
                        color = GlasspadColors.TextMuted,
                        fontFamily = FontFamily.Monospace,
                        fontSize = 10.sp,
                    )
                    Box(
                        modifier = Modifier
                            .width(24.dp)
                            .height(3.dp)
                            .clip(CircleShape)
                            .background(if (rtVal > 0) GlasspadColors.SignalOrange else GlasspadColors.TextSubtle),
                    )
                }
            }
        }
    }
}

@Composable
private fun AnalogTriggerControl(
    label: String,
    tensionEnabled: Boolean,
    fillFromRight: Boolean,
    modifier: Modifier = Modifier,
    onValueChange: (Int) -> Unit,
) {
    var value by remember { mutableIntStateOf(0) }
    val latestOnValueChange by rememberUpdatedState(onValueChange)
    val latestTensionEnabled by rememberUpdatedState(tensionEnabled)
    val view = LocalView.current
    val shape = RoundedCornerShape(10.dp)

    val containerMod = if (value >= 245) {
        Modifier.beigeLeatherSurface(shape = shape)
    } else {
        Modifier.glassSurface(shape = shape, fill = GlasspadColors.GlassFill)
    }

    Box(
        modifier = modifier
            .then(containerMod)
            .pointerInput(fillFromRight) {
                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false)
                    val pointerId = down.id

                    fun computePull(posX: Float): Int {
                        if (size.width <= 0) return 255
                        val rawRatio = if (fillFromRight) {
                            (size.width.toFloat() - posX) / size.width.toFloat()
                        } else {
                            posX / size.width.toFloat()
                        }
                        val ratio = rawRatio.coerceIn(0.05f, 1f)
                        val exponent = if (latestTensionEnabled) 1.75f else 1.0f
                        val shaped = ratio.pow(exponent).coerceIn(0f, 1f)
                        return (shaped * 255f).roundToInt().coerceIn(0, 255)
                    }

                    val initial = computePull(down.position.x)
                    value = initial
                    view.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
                    latestOnValueChange(initial)

                    while (true) {
                        val event = awaitPointerEvent()
                        val change = event.changes.firstOrNull { it.id == pointerId } ?: break
                        if (!change.pressed) {
                            change.consume()
                            break
                        }
                        change.consume()

                        val next = computePull(change.position.x)
                        if (next != value) {
                            value = next
                            latestOnValueChange(next)
                        }
                    }

                    value = 0
                    latestOnValueChange(0)
                }
            },
    ) {
        if (value in 1..244) {
            Box(
                modifier = Modifier
                    .align(if (fillFromRight) Alignment.CenterEnd else Alignment.CenterStart)
                    .fillMaxHeight()
                    .fillMaxWidth(value / 255f)
                    .background(GlasspadColors.LeatherBase.copy(alpha = 0.38f)),
            )
        }
        Text(
            text = label,
            color = if (value >= 245) GlasspadColors.LeatherInk else GlasspadColors.TextPrimary,
            fontFamily = FontFamily.Monospace,
            fontSize = 11.sp,
            fontWeight = FontWeight.SemiBold,
            modifier = Modifier.align(Alignment.Center),
        )
    }
}
