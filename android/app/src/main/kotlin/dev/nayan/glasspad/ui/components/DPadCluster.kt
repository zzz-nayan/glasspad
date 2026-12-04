package dev.nayan.glasspad.ui.components

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import dev.nayan.glasspad.model.GamepadState
import dev.nayan.glasspad.ui.icons.DirectionTriangleIcon
import dev.nayan.glasspad.ui.theme.GlasspadColors
import dev.nayan.glasspad.ui.theme.glassSurface

@Composable
fun DPadCluster(
    onButtonChange: (mask: Int, pressed: Boolean) -> Unit,
) {
    val btnSize = 44.dp

    Box(
        contentAlignment = Alignment.Center,
        modifier = Modifier
            .glassSurface(shape = CircleShape, fill = Color(0x0BFFFFFF))
            .padding(10.dp),
    ) {
        Column(
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            MultiTouchButton(shape = CircleShape, modifier = Modifier.size(btnSize), onPressedChange = {
                onButtonChange(GamepadState.DPAD_UP, it)
            }) { pressed ->
                DirectionTriangleIcon(0, if (pressed) GlasspadColors.LeatherInk else GlasspadColors.TextPrimary)
            }

            Row(
                horizontalArrangement = Arrangement.spacedBy(26.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                MultiTouchButton(shape = CircleShape, modifier = Modifier.size(btnSize), onPressedChange = {
                    onButtonChange(GamepadState.DPAD_LEFT, it)
                }) { pressed ->
                    DirectionTriangleIcon(3, if (pressed) GlasspadColors.LeatherInk else GlasspadColors.TextPrimary)
                }
                MultiTouchButton(shape = CircleShape, modifier = Modifier.size(btnSize), onPressedChange = {
                    onButtonChange(GamepadState.DPAD_RIGHT, it)
                }) { pressed ->
                    DirectionTriangleIcon(1, if (pressed) GlasspadColors.LeatherInk else GlasspadColors.TextPrimary)
                }
            }

            MultiTouchButton(shape = CircleShape, modifier = Modifier.size(btnSize), onPressedChange = {
                onButtonChange(GamepadState.DPAD_DOWN, it)
            }) { pressed ->
                DirectionTriangleIcon(2, if (pressed) GlasspadColors.LeatherInk else GlasspadColors.TextPrimary)
            }
        }
        Spacer(modifier = Modifier.size(4.dp))
    }
}
