package dev.nayan.glasspad.model

import androidx.annotation.DrawableRes
import dev.nayan.glasspad.R

enum class StickArrangement {
    ASYMMETRIC_XBOX,
    SYMMETRIC_PLAYSTATION,
}

enum class FaceGlyph {
    XBOX_A,
    XBOX_B,
    XBOX_X,
    XBOX_Y,
    PS_CROSS,
    PS_CIRCLE,
    PS_SQUARE,
    PS_TRIANGLE,
}

data class FaceButtonSpec(
    val glyph: FaceGlyph,
    val mask: Int,
)

data class ControllerLayoutSpec(
    val id: String,
    val targetHint: Byte,
    @DrawableRes val imageRes: Int,
    val title: String,
    val presetTag: String,
    val subtitle: String,
    val stickArrangement: StickArrangement,
    val leftBumperLabel: String,
    val rightBumperLabel: String,
    val leftTriggerLabel: String,
    val rightTriggerLabel: String,
    val selectLabel: String,
    val guideLabel: String,
    val startLabel: String,
    val captureLabel: String,
    val north: FaceButtonSpec,
    val south: FaceButtonSpec,
    val west: FaceButtonSpec,
    val east: FaceButtonSpec,
)

object ControllerLayouts {
    val Ps5 = ControllerLayoutSpec(
        id = "ps5",
        targetHint = 2,
        imageRes = R.drawable.controller_ps5,
        title = "PS5 DUALSENSE",
        presetTag = "DUALSENSE (DEFAULT)",
        subtitle = "Symmetric sticks • PlayStation symbols • L1/L2 R1/R2",
        stickArrangement = StickArrangement.SYMMETRIC_PLAYSTATION,
        leftBumperLabel = "L1",
        rightBumperLabel = "R1",
        leftTriggerLabel = "L2",
        rightTriggerLabel = "R2",
        selectLabel = "CREATE",
        guideLabel = "PS",
        startLabel = "OPT",
        captureLabel = "TOUCH",
        north = FaceButtonSpec(FaceGlyph.PS_TRIANGLE, GamepadState.Y),
        south = FaceButtonSpec(FaceGlyph.PS_CROSS, GamepadState.A),
        west = FaceButtonSpec(FaceGlyph.PS_SQUARE, GamepadState.X),
        east = FaceButtonSpec(FaceGlyph.PS_CIRCLE, GamepadState.B),
    )

    val Xbox = ControllerLayoutSpec(
        id = "xbox",
        targetHint = 1,
        imageRes = R.drawable.controller_xbox,
        title = "XBOX SERIES",
        presetTag = "XBOX (XINPUT)",
        subtitle = "Asymmetric sticks • ABXY • LB/LT RB/RT",
        stickArrangement = StickArrangement.ASYMMETRIC_XBOX,
        leftBumperLabel = "LB",
        rightBumperLabel = "RB",
        leftTriggerLabel = "LT",
        rightTriggerLabel = "RT",
        selectLabel = "VIEW",
        guideLabel = "XBOX",
        startLabel = "MENU",
        captureLabel = "SHARE",
        north = FaceButtonSpec(FaceGlyph.XBOX_Y, GamepadState.Y),
        south = FaceButtonSpec(FaceGlyph.XBOX_A, GamepadState.A),
        west = FaceButtonSpec(FaceGlyph.XBOX_X, GamepadState.X),
        east = FaceButtonSpec(FaceGlyph.XBOX_B, GamepadState.B),
    )

    val All = listOf(Ps5, Xbox)

    fun byId(id: String): ControllerLayoutSpec = All.firstOrNull { it.id == id } ?: Ps5
}
