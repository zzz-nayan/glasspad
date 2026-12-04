package dev.nayan.glasspad.ui.components

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nayan.glasspad.model.ControllerLayoutSpec
import dev.nayan.glasspad.model.GamepadState

@Composable
fun CenterMenuBar(
    layout: ControllerLayoutSpec,
    onButtonChange: (mask: Int, pressed: Boolean) -> Unit,
) {
    val pillShape = RoundedCornerShape(50)
    val microBtn = Modifier
        .width(56.dp)
        .height(26.dp)
    val wideBtn = Modifier
        .width(68.dp)
        .height(26.dp)

    Row(
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        MultiTouchLabelButton(layout.selectLabel, pillShape, wideBtn, fontSize = 9.sp) {
            onButtonChange(GamepadState.BACK, it)
        }
        MultiTouchLabelButton(layout.guideLabel, pillShape, microBtn, fontSize = 10.sp) {
            onButtonChange(GamepadState.GUIDE, it)
        }
        MultiTouchLabelButton(layout.captureLabel, pillShape, wideBtn, fontSize = 9.sp) {
            onButtonChange(GamepadState.CAPTURE, it)
        }
        MultiTouchLabelButton(layout.startLabel, pillShape, microBtn, fontSize = 9.sp) {
            onButtonChange(GamepadState.START, it)
        }
    }
}
