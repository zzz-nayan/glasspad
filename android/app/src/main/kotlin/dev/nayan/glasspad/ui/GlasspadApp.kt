package dev.nayan.glasspad.ui

import android.content.pm.ActivityInfo
import androidx.activity.compose.BackHandler
import androidx.activity.compose.LocalActivity
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.unit.dp
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import dev.nayan.glasspad.net.ControllerSession
import dev.nayan.glasspad.ui.components.BottomNavPill
import dev.nayan.glasspad.ui.components.MainTab
import dev.nayan.glasspad.ui.components.StartupSplash
import dev.nayan.glasspad.ui.screens.ControllerScreen
import dev.nayan.glasspad.ui.screens.HomeScreen
import dev.nayan.glasspad.ui.screens.LayoutsScreen
import dev.nayan.glasspad.ui.screens.SettingsScreen
import dev.nayan.glasspad.ui.theme.GlasspadColors
import dev.nayan.glasspad.ui.theme.dottedCharcoalBackground

@Composable
fun GlasspadApp(session: ControllerSession) {
    var showSplash by remember { mutableStateOf(true) }
    var activeTab by remember { mutableStateOf(MainTab.HOME) }
    var inController by remember { mutableStateOf(false) }
    var controllerEditMode by remember { mutableStateOf(false) }
    var wasConnectedInPad by remember { mutableStateOf(false) }
    val activity = LocalActivity.current
    val view = LocalView.current

    LaunchedEffect(inController, session.isConnected, session.isConnecting, session.pairingRequired, session.connectionError) {
        if (!inController || controllerEditMode) {
            wasConnectedInPad = false
            return@LaunchedEffect
        }
        if (session.isConnected) {
            wasConnectedInPad = true
        } else if (session.pairingRequired || (wasConnectedInPad && !session.isConnecting)) {
            wasConnectedInPad = false
            inController = false
        }
    }

    DisposableEffect(inController, activity, view) {
        activity?.requestedOrientation = if (inController) {
            ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
        } else {
            ActivityInfo.SCREEN_ORIENTATION_SENSOR_PORTRAIT
        }
        activity?.window?.let { window ->
            val controller = WindowCompat.getInsetsController(window, view)
            controller.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            if (inController) {
                controller.hide(WindowInsetsCompat.Type.systemBars())
            } else {
                controller.show(WindowInsetsCompat.Type.systemBars())
                controller.isAppearanceLightStatusBars = false
                controller.isAppearanceLightNavigationBars = false
            }
        }
        onDispose {}
    }

    AnimatedContent(
        targetState = showSplash,
        transitionSpec = {
            fadeIn(tween(240)) togetherWith fadeOut(tween(320))
        },
        label = "startup-splash-transition",
    ) { splashing ->
        if (splashing) {
            StartupSplash(onFinished = { showSplash = false })
        } else {
            AnimatedContent(
                targetState = inController,
                transitionSpec = {
                    (fadeIn(tween(260)) + scaleIn(initialScale = 0.96f, animationSpec = tween(260))) togetherWith
                        fadeOut(tween(200))
                },
                label = "root-screen-transition",
            ) { showController ->
                if (showController) {
                    BackHandler {
                        controllerEditMode = false
                        inController = false
                    }
                    ControllerScreen(
                        layout = session.selectedLayout,
                        session = session,
                        startInEditMode = controllerEditMode,
                        onBackHome = {
                            controllerEditMode = false
                            inController = false
                        },
                    )
                } else {
                    Box(
                        modifier = Modifier
                            .fillMaxSize()
                            .dottedCharcoalBackground()
                            .statusBarsPadding()
                            .navigationBarsPadding(),
                    ) {
                        AnimatedContent(
                            targetState = activeTab,
                            transitionSpec = {
                                val forward = targetState.ordinal > initialState.ordinal
                                val inSlide = slideInHorizontally(tween(260)) { fullW ->
                                    if (forward) fullW / 4 else -fullW / 4
                                } + fadeIn(tween(240))
                                val outSlide = slideOutHorizontally(tween(220)) { fullW ->
                                    if (forward) -fullW / 5 else fullW / 5
                                } + fadeOut(tween(180))
                                inSlide togetherWith outSlide
                            },
                            label = "tab-transition",
                        ) { tab ->
                            when (tab) {
                                MainTab.HOME -> HomeScreen(
                                    session = session,
                                    onLaunchController = {
                                        if (!session.isConnected && !session.isConnecting) {
                                            session.connect()
                                        }
                                        controllerEditMode = false
                                        inController = true
                                    },
                                    onOpenLayouts = { activeTab = MainTab.LAYOUTS },
                                )
                                MainTab.LAYOUTS -> LayoutsScreen(
                                    session = session,
                                    onOpenLayout = {
                                        if (!session.isConnected && !session.isConnecting) {
                                            session.connect()
                                        }
                                        controllerEditMode = false
                                        inController = true
                                    },
                                    onCustomizeLayout = {
                                        controllerEditMode = true
                                        inController = true
                                    },
                                )
                                MainTab.SETTINGS -> SettingsScreen(
                                    session = session,
                                    onCustomizeActiveLayout = {
                                        controllerEditMode = true
                                        inController = true
                                    },
                                )
                            }
                        }

                        Box(
                            modifier = Modifier
                                .align(Alignment.BottomCenter)
                                .fillMaxWidth()
                                .height(92.dp)
                                .background(
                                    Brush.verticalGradient(
                                        listOf(
                                            Color.Transparent,
                                            GlasspadColors.CharcoalDeep.copy(alpha = 0.88f),
                                        ),
                                    ),
                                ),
                        )

                        BottomNavPill(
                            activeTab = activeTab,
                            onSelectTab = { activeTab = it },
                            modifier = Modifier
                                .align(Alignment.BottomCenter)
                                .padding(bottom = 16.dp),
                        )
                    }
                }
            }
        }
    }
}
