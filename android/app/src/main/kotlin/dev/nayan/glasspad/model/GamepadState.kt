package dev.nayan.glasspad.model

data class GamepadState(
    val buttons: Int = 0,
    val lx: Short = 0,
    val ly: Short = 0,
    val rx: Short = 0,
    val ry: Short = 0,
    val l2: Int = 0,
    val r2: Int = 0,
) {
    fun withButton(mask: Int, pressed: Boolean): GamepadState {
        val next = if (pressed) buttons or mask else buttons and mask.inv()
        return copy(buttons = next)
    }

    companion object {
        const val DPAD_UP = 0x0001
        const val DPAD_DOWN = 0x0002
        const val DPAD_LEFT = 0x0004
        const val DPAD_RIGHT = 0x0008
        const val START = 0x0010
        const val BACK = 0x0020
        const val L3 = 0x0040
        const val R3 = 0x0080
        const val LB = 0x0100
        const val RB = 0x0200
        const val GUIDE = 0x0400
        const val CAPTURE = 0x0800
        const val A = 0x1000
        const val B = 0x2000
        const val X = 0x4000
        const val Y = 0x8000
    }
}
