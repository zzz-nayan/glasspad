package dev.nayan.glasspad.ui.screens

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
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.unit.dp
import dev.nayan.glasspad.model.ControllerLayoutSpec
import dev.nayan.glasspad.model.GamepadState
import dev.nayan.glasspad.model.StickArrangement
import dev.nayan.glasspad.net.ControllerSession
import dev.nayan.glasspad.ui.components.ActionCluster
import dev.nayan.glasspad.ui.components.AnalogStick
import dev.nayan.glasspad.ui.components.CenterMenuBar
import dev.nayan.glasspad.ui.components.DPadCluster
import dev.nayan.glasspad.ui.components.ShoulderTriggers
import dev.nayan.glasspad.ui.components.TouchpadSurface
import dev.nayan.glasspad.ui.theme.GlasspadColors
import dev.nayan.glasspad.ui.theme.dottedCharcoalBackground

@Composable
fun ControllerScreen(
    layout: ControllerLayoutSpec,
    session: ControllerSession,
    onBackHome: () -> Unit,
) {
    val view = LocalView.current
    DisposableEffect(view) {
        view.keepScreenOn = true
        onDispose {
            view.keepScreenOn = false
        }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .dottedCharcoalBackground(baseColor = GlasspadColors.Charcoal, dotAlpha = 0.07f)
            .displayCutoutPadding()
            .navigationBarsPadding()
            .padding(horizontal = 22.dp, vertical = 10.dp),
        verticalArrangement = Arrangement.SpaceBetween,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        ShoulderTriggers(
            layout = layout,
            session = session,
            onButtonChange = { mask, pressed ->
                session.updateState { it.withButton(mask, pressed) }
            },
            onTriggerChange = { isLeft, value ->
                session.updateState { if (isLeft) it.copy(l2 = value) else it.copy(r2 = value) }
            },
            onBackHome = onBackHome,
        )

        // Thumb zones + generous top-center Touchpad area (PlayStation layout only)
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .weight(1f),
        ) {
            if (layout.stickArrangement == StickArrangement.SYMMETRIC_PLAYSTATION) {
                TouchpadSurface(
                    modifier = Modifier
                        .align(Alignment.TopCenter)
                        .padding(top = 6.dp)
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

            Row(
                modifier = Modifier
                    .fillMaxSize()
                    .padding(horizontal = 8.dp),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.Bottom,
            ) {
                LeftThumbArc(layout = layout, session = session)
                RightThumbArc(layout = layout, session = session)
            }
        }

        CenterMenuBar(layout = layout) { mask, pressed ->
            session.updateState { it.withButton(mask, pressed) }
        }
    }
}

@Composable
private fun LeftThumbArc(
    layout: ControllerLayoutSpec,
    session: ControllerSession,
) {
    Row(
        horizontalArrangement = Arrangement.spacedBy(20.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        when (layout.stickArrangement) {
            StickArrangement.SYMMETRIC_PLAYSTATION -> {
                Box(modifier = Modifier.padding(bottom = 36.dp)) {
                    DPadCluster { mask, pressed ->
                        session.updateState { it.withButton(mask, pressed) }
                    }
                }
                Box(modifier = Modifier.padding(bottom = 6.dp)) {
                    AnalogStick(
                        size = 144.dp,
                        onMove = { x, y -> session.updateState { it.copy(lx = x, ly = y) } },
                        onClickChange = { pressed -> session.updateState { it.withButton(GamepadState.L3, pressed) } },
                    )
                }
            }
            StickArrangement.ASYMMETRIC_XBOX -> {
                Box(modifier = Modifier.padding(bottom = 38.dp)) {
                    AnalogStick(
                        size = 144.dp,
                        onMove = { x, y -> session.updateState { it.copy(lx = x, ly = y) } },
                        onClickChange = { pressed -> session.updateState { it.withButton(GamepadState.L3, pressed) } },
                    )
                }
                Box(modifier = Modifier.padding(bottom = 6.dp)) {
                    DPadCluster { mask, pressed ->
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
) {
    Row(
        horizontalArrangement = Arrangement.spacedBy(20.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(modifier = Modifier.padding(bottom = 6.dp)) {
            AnalogStick(
                size = 144.dp,
                showGripDots = false,
                onMove = { x, y -> session.updateState { it.copy(rx = x, ry = y) } },
                onClickChange = { pressed -> session.updateState { it.withButton(GamepadState.R3, pressed) } },
            )
        }
        Box(modifier = Modifier.padding(bottom = 36.dp)) {
            ActionCluster(layout = layout) { mask, pressed ->
                session.updateState { it.withButton(mask, pressed) }
            }
        }
    }
}
