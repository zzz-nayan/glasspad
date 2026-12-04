package dev.nayan.glasspad.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nayan.glasspad.model.ControllerLayoutSpec
import dev.nayan.glasspad.model.ControllerLayouts
import dev.nayan.glasspad.net.ControllerSession
import dev.nayan.glasspad.ui.icons.ArrowVectorIcon
import dev.nayan.glasspad.ui.icons.FaceGlyphVector
import dev.nayan.glasspad.ui.theme.GlasspadColors
import dev.nayan.glasspad.ui.theme.beigeLeatherSurface
import dev.nayan.glasspad.ui.theme.glassSurface

@Composable
fun LayoutsScreen(
    session: ControllerSession,
    onOpenLayout: (ControllerLayoutSpec) -> Unit,
) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 20.dp)
            .padding(top = 18.dp, bottom = 96.dp),
        verticalArrangement = Arrangement.spacedBy(18.dp),
    ) {
        Text(
            text = "LAYOUTS",
            color = GlasspadColors.TextPrimary,
            fontSize = 22.sp,
            fontWeight = FontWeight.SemiBold,
            letterSpacing = 1.5.sp,
        )

        SectionTag(title = "Choose Layout", dotActive = true)

        ControllerLayouts.All.forEach { layout ->
            val isSelected = session.selectedLayout.id == layout.id
            LayoutCard(
                layout = layout,
                selected = isSelected,
                onSelect = { session.selectLayout(layout) },
                onLaunch = {
                    session.selectLayout(layout)
                    onOpenLayout(layout)
                },
            )
        }
    }
}

@Composable
private fun LayoutCard(
    layout: ControllerLayoutSpec,
    selected: Boolean,
    onSelect: () -> Unit,
    onLaunch: () -> Unit,
) {
    val cardShape = RoundedCornerShape(16.dp)
    val fill = if (selected) GlasspadColors.GlassFillStrong else GlasspadColors.GlassFill

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .glassSurface(shape = cardShape, fill = fill)
            .clickable(onClick = onSelect)
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Box(
                    modifier = Modifier
                        .size(8.dp)
                        .clip(CircleShape)
                        .background(if (selected) GlasspadColors.SignalOrange else GlasspadColors.TextSubtle),
                )
                Text(
                    text = layout.title,
                    color = GlasspadColors.TextPrimary,
                    fontFamily = FontFamily.Monospace,
                    fontSize = 15.sp,
                    fontWeight = FontWeight.SemiBold,
                )
            }

            Text(
                text = if (selected) "ACTIVE" else "TAP TO PICK",
                color = if (selected) GlasspadColors.SignalOrange else GlasspadColors.TextSubtle,
                fontFamily = FontFamily.Monospace,
                fontSize = 10.sp,
            )
        }

        Text(
            text = layout.subtitle,
            color = GlasspadColors.TextMuted,
            fontSize = 12.sp,
        )

        // Vector glyph preview + direct launch pill
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Row(
                modifier = Modifier
                    .glassSurface(RoundedCornerShape(10.dp))
                    .padding(horizontal = 10.dp, vertical = 6.dp),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                FaceGlyphVector(layout.north.glyph, GlasspadColors.TextPrimary, size = 14.dp)
                FaceGlyphVector(layout.east.glyph, GlasspadColors.TextPrimary, size = 14.dp)
                FaceGlyphVector(layout.south.glyph, GlasspadColors.TextPrimary, size = 14.dp)
                FaceGlyphVector(layout.west.glyph, GlasspadColors.TextPrimary, size = 14.dp)
            }

            Row(
                modifier = Modifier
                    .height(38.dp)
                    .then(
                        if (selected) {
                            Modifier.beigeLeatherSurface(RoundedCornerShape(10.dp))
                        } else {
                            Modifier.glassSurface(RoundedCornerShape(10.dp), fill = GlasspadColors.GlassFillStrong)
                        },
                    )
                    .clickable(onClick = onLaunch)
                    .padding(horizontal = 14.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = "OPEN PAD",
                    color = if (selected) GlasspadColors.LeatherInk else GlasspadColors.TextPrimary,
                    fontFamily = FontFamily.Monospace,
                    fontSize = 11.sp,
                    fontWeight = FontWeight.Bold,
                )
                Spacer(modifier = Modifier.width(6.dp))
                ArrowVectorIcon(
                    color = if (selected) GlasspadColors.LeatherInk else GlasspadColors.TextPrimary,
                    size = 13.dp,
                )
            }
        }
    }
}
