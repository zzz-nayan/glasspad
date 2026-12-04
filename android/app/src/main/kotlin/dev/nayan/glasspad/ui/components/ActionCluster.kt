package dev.nayan.glasspad.ui.components

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import dev.nayan.glasspad.model.ControllerLayoutSpec
import dev.nayan.glasspad.model.FaceButtonSpec
import dev.nayan.glasspad.ui.icons.FaceGlyphVector
import dev.nayan.glasspad.ui.theme.GlasspadColors

@Composable
fun ActionCluster(
    layout: ControllerLayoutSpec,
    onButtonChange: (mask: Int, pressed: Boolean) -> Unit,
) {
    Column(
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        FacePadButton(layout.north, onButtonChange)
        Row(horizontalArrangement = Arrangement.spacedBy(28.dp)) {
            FacePadButton(layout.west, onButtonChange)
            FacePadButton(layout.east, onButtonChange)
        }
        FacePadButton(layout.south, onButtonChange)
    }
}

@Composable
private fun FacePadButton(
    spec: FaceButtonSpec,
    onButtonChange: (mask: Int, pressed: Boolean) -> Unit,
) {
    MultiTouchButton(
        shape = CircleShape,
        modifier = Modifier.size(54.dp),
        onPressedChange = { onButtonChange(spec.mask, it) },
    ) { pressed ->
        FaceGlyphVector(
            glyph = spec.glyph,
            color = if (pressed) GlasspadColors.LeatherInk else GlasspadColors.TextPrimary,
            size = 22.dp,
        )
    }
}
