package dev.nayan.glasspad.ui.screens

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.displayCutoutPadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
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
import dev.nayan.glasspad.model.StickArrangement
import dev.nayan.glasspad.net.ControllerSession
import dev.nayan.glasspad.ui.components.ActionCluster
import dev.nayan.glasspad.ui.components.AnalogStick
import dev.nayan.glasspad.ui.components.CenterMenuBar
import dev.nayan.glasspad.ui.components.DPadCluster
import dev.nayan.glasspad.ui.components.EditableControlSlot
import dev.nayan.glasspad.ui.components.MultiTouchButton
import dev.nayan.glasspad.ui.components.ShoulderTriggers
import dev.nayan.glasspad.ui.components.TouchpadSurface
import dev.nayan.glasspad.ui.theme.GlasspadColors
import dev.nayan.glasspad.ui.theme.beigeLeatherSurface
import dev.nayan.glasspad.ui.theme.dottedCharcoalBackground
import dev.nayan.glasspad.ui.theme.glassSurface
import kotlin.math.roundToInt

@Composable
fun ControllerScreen(
    layout: ControllerLayoutSpec,
    session: ControllerSession,
    startInEditMode: Boolean = false,
    onBackHome: () -> Unit,
) {
    val view = LocalView.current
    DisposableEffect(view) {
        view.keepScreenOn = true
        onDispose {
            view.keepScreenOn = false
        }
    }

    var editMode by remember(layout.id, startInEditMode) { mutableStateOf(startInEditMode) }
    var selectedControl by remember(layout.id) { mutableStateOf(EditableControl.LEFT_STICK) }
    val undoStack = remember(layout.id) { mutableStateListOf<CustomLayoutConfig>() }
    val customConfig = session.customLayoutFor(layout.id)
    val globalAlpha = session.buttonOpacity

    fun pushUndoSnapshot() {
        val snap = session.customLayoutFor(layout.id)
        if (undoStack.lastOrNull() != snap) {
            if (undoStack.size >= 6) {
                undoStack.removeAt(0)
            }
            undoStack.add(snap)
        }
    }

    fun updateTransform(ctrl: EditableControl, next: ControlTransform, recordUndo: Boolean = false) {
        if (recordUndo) pushUndoSnapshot()
        session.updateControlTransform(layout.id, ctrl, next)
    }

    Box(
        modifier = Modifier
            .fillMaxSize()
            .dottedCharcoalBackground(baseColor = GlasspadColors.Charcoal, dotAlpha = 0.07f)
            .displayCutoutPadding()
            .navigationBarsPadding(),
    ) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(horizontal = 22.dp, vertical = 10.dp),
            verticalArrangement = Arrangement.SpaceBetween,
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            ShoulderTriggers(
                layout = layout,
                session = session,
                editMode = editMode,
                selectedControl = if (editMode) selectedControl else null,
                customConfig = customConfig,
                onSelectControl = { selectedControl = it },
                onDragStart = ::pushUndoSnapshot,
                onTransformChange = { ctrl, next -> updateTransform(ctrl, next, recordUndo = false) },
                onToggleEditMode = { editMode = !editMode },
                onButtonChange = { mask, pressed ->
                    session.updateState { it.withButton(mask, pressed) }
                },
                onTriggerChange = { isLeft, value ->
                    session.updateState { if (isLeft) it.copy(l2 = value) else it.copy(r2 = value) }
                },
                onBackHome = onBackHome,
            )

            // Thumb zones + top-center Touchpad area (PlayStation layout only)
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .weight(1f),
            ) {
                if (layout.stickArrangement == StickArrangement.SYMMETRIC_PLAYSTATION) {
                    EditableControlSlot(
                        control = EditableControl.TOUCHPAD,
                        editMode = editMode,
                        selected = selectedControl == EditableControl.TOUCHPAD,
                        transform = customConfig.of(EditableControl.TOUCHPAD),
                        globalAlpha = globalAlpha,
                        onSelect = { selectedControl = EditableControl.TOUCHPAD },
                        onDragStart = ::pushUndoSnapshot,
                        onTransformChange = { updateTransform(EditableControl.TOUCHPAD, it) },
                        modifier = Modifier
                            .align(Alignment.TopCenter)
                            .padding(top = 6.dp),
                    ) {
                        TouchpadSurface(
                            modifier = Modifier
                                .width(236.dp)
                                .height(102.dp),
                            onTouchUpdate = { active, clicked, trackingId, x, y ->
                                session.sendTouchpad(active, clicked, trackingId, x, y)
                            },
                            onClickButton = { pressed ->
                                session.updateState { it.withButton(GamepadState.CAPTURE, pressed) }
                            },
                        )
                    }
                }

                Row(
                    modifier = Modifier
                        .fillMaxSize()
                        .padding(horizontal = 8.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.Bottom,
                ) {
                    LeftThumbArc(
                        layout = layout,
                        session = session,
                        editMode = editMode,
                        selectedControl = selectedControl,
                        customConfig = customConfig,
                        globalAlpha = globalAlpha,
                        onSelect = { selectedControl = it },
                        onDragStart = ::pushUndoSnapshot,
                        onTransformChange = { ctrl, next -> updateTransform(ctrl, next) },
                    )
                    RightThumbArc(
                        layout = layout,
                        session = session,
                        editMode = editMode,
                        selectedControl = selectedControl,
                        customConfig = customConfig,
                        globalAlpha = globalAlpha,
                        onSelect = { selectedControl = it },
                        onDragStart = ::pushUndoSnapshot,
                        onTransformChange = { ctrl, next -> updateTransform(ctrl, next) },
                    )
                }

                if (session.paddlesEnabled) {
                    EditableControlSlot(
                        control = EditableControl.PADDLES,
                        editMode = editMode,
                        selected = selectedControl == EditableControl.PADDLES,
                        transform = customConfig.of(EditableControl.PADDLES),
                        globalAlpha = globalAlpha,
                        onSelect = { selectedControl = EditableControl.PADDLES },
                        onDragStart = ::pushUndoSnapshot,
                        onTransformChange = { updateTransform(EditableControl.PADDLES, it) },
                        modifier = Modifier
                            .align(Alignment.BottomCenter)
                            .padding(bottom = 10.dp),
                    ) {
                        BackPaddleCluster(
                            onPaddleChange = { idx, pressed -> session.setPaddle(idx, pressed) },
                        )
                    }
                }
            }

            EditableControlSlot(
                control = EditableControl.CENTER_BAR,
                editMode = editMode,
                selected = selectedControl == EditableControl.CENTER_BAR,
                transform = customConfig.of(EditableControl.CENTER_BAR),
                globalAlpha = globalAlpha,
                onSelect = { selectedControl = EditableControl.CENTER_BAR },
                onDragStart = ::pushUndoSnapshot,
                onTransformChange = { updateTransform(EditableControl.CENTER_BAR, it) },
            ) {
                CenterMenuBar(layout = layout) { mask, pressed ->
                    session.updateState { it.withButton(mask, pressed) }
                }
            }
        }

        if (editMode) {
            val currentTransform = customConfig.of(selectedControl)
            LayoutEditorBar(
                selectedLabel = selectedControl.label,
                scale = currentTransform.scale,
                alpha = currentTransform.alpha,
                canUndo = undoStack.isNotEmpty(),
                onScaleDelta = { delta ->
                    updateTransform(
                        selectedControl,
                        currentTransform.copy(scale = currentTransform.scale + delta),
                        recordUndo = true,
                    )
                },
                onAlphaDelta = { delta ->
                    updateTransform(
                        selectedControl,
                        currentTransform.copy(alpha = currentTransform.alpha + delta),
                        recordUndo = true,
                    )
                },
                onUndo = {
                    if (undoStack.isNotEmpty()) {
                        val prev = undoStack.removeAt(undoStack.lastIndex)
                        session.replaceCustomLayout(layout.id, prev)
                    }
                },
                onReset = {
                    pushUndoSnapshot()
                    session.resetCustomLayout(layout.id)
                },
                onDone = { editMode = false },
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .padding(bottom = 10.dp),
            )
        }
    }
}

@Composable
private fun LayoutEditorBar(
    selectedLabel: String,
    scale: Float,
    alpha: Float,
    canUndo: Boolean,
    onScaleDelta: (Float) -> Unit,
    onAlphaDelta: (Float) -> Unit,
    onUndo: () -> Unit,
    onReset: () -> Unit,
    onDone: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val pillShape = RoundedCornerShape(50)
    Row(
        modifier = modifier
            .glassSurface(pillShape, fill = GlasspadColors.SurfaceDark)
            .padding(horizontal = 12.dp, vertical = 7.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = selectedLabel,
            color = GlasspadColors.SignalOrange,
            fontFamily = FontFamily.Monospace,
            fontSize = 10.sp,
            fontWeight = FontWeight.Bold,
        )

        EditorActionChip("-") { onScaleDelta(-0.08f) }
        Text(
            text = "${(scale * 100f).roundToInt()}%",
            color = GlasspadColors.TextPrimary,
            fontFamily = FontFamily.Monospace,
            fontSize = 10.sp,
        )
        EditorActionChip("+") { onScaleDelta(+0.08f) }

        EditorActionChip("α-") { onAlphaDelta(-0.10f) }
        Text(
            text = "${(alpha * 100f).roundToInt()}%",
            color = GlasspadColors.TextMuted,
            fontFamily = FontFamily.Monospace,
            fontSize = 10.sp,
        )
        EditorActionChip("α+") { onAlphaDelta(+0.10f) }

        EditorActionChip(
            label = "UNDO",
            textColor = if (canUndo) GlasspadColors.TextPrimary else GlasspadColors.TextSubtle,
            onClick = { if (canUndo) onUndo() },
        )
        EditorActionChip("RESET", textColor = GlasspadColors.TextMuted, onClick = onReset)

        Text(
            text = "DONE",
            color = GlasspadColors.LeatherInk,
            fontFamily = FontFamily.Monospace,
            fontSize = 10.sp,
            fontWeight = FontWeight.Bold,
            modifier = Modifier
                .beigeLeatherSurface(pillShape)
                .clickable(onClick = onDone)
                .padding(horizontal = 12.dp, vertical = 5.dp),
        )
    }
}

@Composable
private fun EditorActionChip(
    label: String,
    textColor: androidx.compose.ui.graphics.Color = GlasspadColors.TextPrimary,
    onClick: () -> Unit,
) {
    val pillShape = RoundedCornerShape(50)
    Text(
        text = label,
        color = textColor,
        fontFamily = FontFamily.Monospace,
        fontSize = 10.sp,
        fontWeight = FontWeight.SemiBold,
        modifier = Modifier
            .glassSurface(pillShape, fill = GlasspadColors.GlassFillStrong)
            .clip(pillShape)
            .clickable(onClick = onClick)
            .padding(horizontal = 10.dp, vertical = 5.dp),
    )
}

@Composable
private fun LeftThumbArc(
    layout: ControllerLayoutSpec,
    session: ControllerSession,
    editMode: Boolean,
    selectedControl: EditableControl,
    customConfig: CustomLayoutConfig,
    globalAlpha: Float,
    onSelect: (EditableControl) -> Unit,
    onDragStart: () -> Unit,
    onTransformChange: (EditableControl, ControlTransform) -> Unit,
) {
    Box(
        modifier = Modifier
            .width(256.dp)
            .height(222.dp),
    ) {
        when (layout.stickArrangement) {
            StickArrangement.SYMMETRIC_PLAYSTATION -> {
                EditableControlSlot(
                    control = EditableControl.DPAD,
                    editMode = editMode,
                    selected = selectedControl == EditableControl.DPAD,
                    transform = customConfig.of(EditableControl.DPAD),
                    globalAlpha = globalAlpha,
                    onSelect = { onSelect(EditableControl.DPAD) },
                    onDragStart = onDragStart,
                    onTransformChange = { onTransformChange(EditableControl.DPAD, it) },
                    modifier = Modifier.align(Alignment.TopStart),
                ) {
                    DPadCluster(size = 138.dp) { mask, pressed ->
                        session.updateState { it.withButton(mask, pressed) }
                    }
                }
                EditableControlSlot(
                    control = EditableControl.LEFT_STICK,
                    editMode = editMode,
                    selected = selectedControl == EditableControl.LEFT_STICK,
                    transform = customConfig.of(EditableControl.LEFT_STICK),
                    globalAlpha = globalAlpha,
                    onSelect = { onSelect(EditableControl.LEFT_STICK) },
                    onDragStart = onDragStart,
                    onTransformChange = { onTransformChange(EditableControl.LEFT_STICK, it) },
                    modifier = Modifier.align(Alignment.BottomEnd),
                ) {
                    AnalogStick(
                        size = 134.dp,
                        onMove = { x, y -> session.updateState { it.copy(lx = x, ly = y) } },
                        onClickChange = { pressed -> session.updateState { it.withButton(GamepadState.L3, pressed) } },
                    )
                }
            }
            StickArrangement.ASYMMETRIC_XBOX -> {
                EditableControlSlot(
                    control = EditableControl.LEFT_STICK,
                    editMode = editMode,
                    selected = selectedControl == EditableControl.LEFT_STICK,
                    transform = customConfig.of(EditableControl.LEFT_STICK),
                    globalAlpha = globalAlpha,
                    onSelect = { onSelect(EditableControl.LEFT_STICK) },
                    onDragStart = onDragStart,
                    onTransformChange = { onTransformChange(EditableControl.LEFT_STICK, it) },
                    modifier = Modifier.align(Alignment.TopStart),
                ) {
                    AnalogStick(
                        size = 134.dp,
                        onMove = { x, y -> session.updateState { it.copy(lx = x, ly = y) } },
                        onClickChange = { pressed -> session.updateState { it.withButton(GamepadState.L3, pressed) } },
                    )
                }
                EditableControlSlot(
                    control = EditableControl.DPAD,
                    editMode = editMode,
                    selected = selectedControl == EditableControl.DPAD,
                    transform = customConfig.of(EditableControl.DPAD),
                    globalAlpha = globalAlpha,
                    onSelect = { onSelect(EditableControl.DPAD) },
                    onDragStart = onDragStart,
                    onTransformChange = { onTransformChange(EditableControl.DPAD, it) },
                    modifier = Modifier.align(Alignment.BottomEnd),
                ) {
                    DPadCluster(size = 138.dp) { mask, pressed ->
                        session.updateState { it.withButton(mask, pressed) }
                    }
                }
            }
        }
    }
}

@Composable
private fun RightThumbArc(
    layout: ControllerLayoutSpec,
    session: ControllerSession,
    editMode: Boolean,
    selectedControl: EditableControl,
    customConfig: CustomLayoutConfig,
    globalAlpha: Float,
    onSelect: (EditableControl) -> Unit,
    onDragStart: () -> Unit,
    onTransformChange: (EditableControl, ControlTransform) -> Unit,
) {
    Box(
        modifier = Modifier
            .width(256.dp)
            .height(222.dp),
    ) {
        EditableControlSlot(
            control = EditableControl.RIGHT_STICK,
            editMode = editMode,
            selected = selectedControl == EditableControl.RIGHT_STICK,
            transform = customConfig.of(EditableControl.RIGHT_STICK),
            globalAlpha = globalAlpha,
            onSelect = { onSelect(EditableControl.RIGHT_STICK) },
            onDragStart = onDragStart,
            onTransformChange = { onTransformChange(EditableControl.RIGHT_STICK, it) },
            modifier = Modifier.align(Alignment.BottomStart),
        ) {
            AnalogStick(
                size = 134.dp,
                showGripDots = false,
                onMove = { x, y -> session.updateState { it.copy(rx = x, ry = y) } },
                onClickChange = { pressed -> session.updateState { it.withButton(GamepadState.R3, pressed) } },
            )
        }
        EditableControlSlot(
            control = EditableControl.FACE_BUTTONS,
            editMode = editMode,
            selected = selectedControl == EditableControl.FACE_BUTTONS,
            transform = customConfig.of(EditableControl.FACE_BUTTONS),
            globalAlpha = globalAlpha,
            onSelect = { onSelect(EditableControl.FACE_BUTTONS) },
            onDragStart = onDragStart,
            onTransformChange = { onTransformChange(EditableControl.FACE_BUTTONS, it) },
            modifier = Modifier.align(Alignment.TopEnd),
        ) {
            ActionCluster(layout = layout) { mask, pressed ->
                session.updateState { it.withButton(mask, pressed) }
            }
        }
    }
}

@Composable
private fun BackPaddleCluster(
    modifier: Modifier = Modifier,
    onPaddleChange: (index: Int, pressed: Boolean) -> Unit,
) {
    Column(
        modifier = modifier,
        verticalArrangement = Arrangement.spacedBy(8.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            PaddleButton(label = "P1") { onPaddleChange(0, it) }
            PaddleButton(label = "P3") { onPaddleChange(2, it) }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            PaddleButton(label = "P2") { onPaddleChange(1, it) }
            PaddleButton(label = "P4") { onPaddleChange(3, it) }
        }
    }
}

@Composable
private fun PaddleButton(
    label: String,
    onPressedChange: (Boolean) -> Unit,
) {
    val shape = RoundedCornerShape(10.dp)
    MultiTouchButton(
        shape = shape,
        modifier = Modifier
            .width(48.dp)
            .height(32.dp),
        onPressedChange = onPressedChange,
    ) { pressed ->
        Text(
            text = label,
            color = if (pressed) GlasspadColors.LeatherInk else GlasspadColors.TextPrimary,
            fontFamily = FontFamily.Monospace,
            fontSize = 11.sp,
            fontWeight = FontWeight.SemiBold,
        )
    }
}
