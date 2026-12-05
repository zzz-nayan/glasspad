package dev.nayan.glasspad.ui.components

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.unit.dp
import dev.nayan.glasspad.ui.icons.HomeVectorIcon
import dev.nayan.glasspad.ui.icons.LayoutsVectorIcon
import dev.nayan.glasspad.ui.icons.SettingsVectorIcon
import dev.nayan.glasspad.ui.theme.GlasspadColors
import dev.nayan.glasspad.ui.theme.beigeLeatherSurface
import dev.nayan.glasspad.ui.theme.glassSurface

enum class MainTab {
    HOME,
    LAYOUTS,
    SETTINGS,
}

@Composable
fun BottomNavPill(
    activeTab: MainTab,
    onSelectTab: (MainTab) -> Unit,
    modifier: Modifier = Modifier,
) {
    val outerShape = RoundedCornerShape(50)
    val itemShape = RoundedCornerShape(50)
    val itemWidth = 66.dp
    val itemHeight = 42.dp
    val gap = 6.dp

    val targetOffset = (itemWidth + gap) * activeTab.ordinal
    val pillOffset by animateDpAsState(
        targetValue = targetOffset,
        animationSpec = spring(
            dampingRatio = 0.80f,
            stiffness = Spring.StiffnessMediumLow,
        ),
        label = "nav-pill-slide",
    )

    val homeIconColor by animateColorAsState(
        targetValue = if (activeTab == MainTab.HOME) GlasspadColors.LeatherInk else GlasspadColors.TextMuted,
        animationSpec = tween(220),
        label = "home-icon-color",
    )
    val layoutsIconColor by animateColorAsState(
        targetValue = if (activeTab == MainTab.LAYOUTS) GlasspadColors.LeatherInk else GlasspadColors.TextMuted,
        animationSpec = tween(220),
        label = "layouts-icon-color",
    )
    val settingsIconColor by animateColorAsState(
        targetValue = if (activeTab == MainTab.SETTINGS) GlasspadColors.LeatherInk else GlasspadColors.TextMuted,
        animationSpec = tween(220),
        label = "settings-icon-color",
    )

    Box(
        modifier = modifier
            .glassSurface(shape = outerShape, fill = GlasspadColors.SurfaceDark.copy(alpha = 0.94f))
            .padding(6.dp),
    ) {
        // Sliding warm beige leather indicator behind the icons
        Box(
            modifier = Modifier
                .offset(x = pillOffset)
                .width(itemWidth)
                .height(itemHeight)
                .beigeLeatherSurface(shape = itemShape),
        )

        Row(verticalAlignment = Alignment.CenterVertically) {
            NavPillItem(itemWidth, itemHeight, itemShape, { onSelectTab(MainTab.HOME) }) {
                HomeVectorIcon(color = homeIconColor, size = 20.dp)
            }
            Box(modifier = Modifier.width(gap))
            NavPillItem(itemWidth, itemHeight, itemShape, { onSelectTab(MainTab.LAYOUTS) }) {
                LayoutsVectorIcon(color = layoutsIconColor, size = 20.dp)
            }
            Box(modifier = Modifier.width(gap))
            NavPillItem(itemWidth, itemHeight, itemShape, { onSelectTab(MainTab.SETTINGS) }) {
                SettingsVectorIcon(color = settingsIconColor, size = 20.dp)
            }
        }
    }
}

@Composable
private fun NavPillItem(
    width: androidx.compose.ui.unit.Dp,
    height: androidx.compose.ui.unit.Dp,
    shape: RoundedCornerShape,
    onClick: () -> Unit,
    icon: @Composable () -> Unit,
) {
    Box(
        contentAlignment = Alignment.Center,
        modifier = Modifier
            .width(width)
            .height(height)
            .clip(shape)
            .clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                onClick = onClick,
            ),
    ) {
        icon()
    }
}
