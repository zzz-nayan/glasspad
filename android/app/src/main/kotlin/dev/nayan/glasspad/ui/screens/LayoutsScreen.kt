package dev.nayan.glasspad.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nayan.glasspad.model.ControllerLayoutSpec
import dev.nayan.glasspad.model.ControllerLayouts
import dev.nayan.glasspad.net.ControllerSession
import dev.nayan.glasspad.ui.components.LayoutTileCard
import dev.nayan.glasspad.ui.components.LayoutTileMenuItem
import dev.nayan.glasspad.ui.theme.GlasspadColors

@Composable
fun LayoutsScreen(
    session: ControllerSession,
    onOpenLayout: (ControllerLayoutSpec) -> Unit,
    onCustomizeLayout: (ControllerLayoutSpec) -> Unit,
) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 20.dp)
            .padding(top = 24.dp, bottom = 96.dp),
        verticalArrangement = Arrangement.spacedBy(18.dp),
    ) {
        Text(
            text = "LAYOUTS",
            color = GlasspadColors.TextPrimary,
            fontSize = 22.sp,
            fontWeight = FontWeight.SemiBold,
            letterSpacing = 1.5.sp,
        )

        Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
            ControllerLayouts.All.chunked(2).forEach { rowLayouts ->
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(14.dp),
                ) {
                    rowLayouts.forEach { layout ->
                        LayoutTileCard(
                            title = layout.title,
                            imageRes = layout.imageRes,
                            selected = session.selectedLayout.id == layout.id,
                            onClick = {
                                session.selectLayout(layout)
                                onOpenLayout(layout)
                            },
                            menuItems = listOf(
                                LayoutTileMenuItem("Set Active") {
                                    session.selectLayout(layout)
                                },
                                LayoutTileMenuItem("Open Layout") {
                                    session.selectLayout(layout)
                                    onOpenLayout(layout)
                                },
                                LayoutTileMenuItem("Customize") {
                                    session.selectLayout(layout)
                                    onCustomizeLayout(layout)
                                },
                            ),
                            modifier = Modifier.weight(1f),
                        )
                    }
                    if (rowLayouts.size == 1) {
                        Spacer(modifier = Modifier.weight(1f))
                    }
                }
            }
        }
    }
}
