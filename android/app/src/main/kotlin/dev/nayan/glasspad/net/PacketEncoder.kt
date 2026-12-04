package dev.nayan.glasspad.net

import dev.nayan.glasspad.model.GamepadState
import java.nio.ByteBuffer
import java.nio.ByteOrder

object PacketEncoder {
    const val INPUT_PACKET_LEN = 16
    const val RUMBLE_PACKET_LEN = 4

    fun encodeInput(state: GamepadState, sequence: Int, out: ByteArray) {
        val buf = ByteBuffer.wrap(out, 0, INPUT_PACKET_LEN).order(ByteOrder.LITTLE_ENDIAN)
        buf.put(0x44.toByte())
        buf.put(0x53.toByte())
        buf.putShort(state.buttons.toShort())
        buf.putShort(state.lx)
        buf.putShort(state.ly)
        buf.putShort(state.rx)
        buf.putShort(state.ry)
        buf.put((state.l2 and 0xFF).toByte())
        buf.put((state.r2 and 0xFF).toByte())
        buf.putShort((sequence and 0xFFFF).toShort())
    }

    fun decodeRumble(buf: ByteArray, len: Int): Pair<Int, Int>? {
        if (len < RUMBLE_PACKET_LEN) return null
        if (buf[0] != 0x52.toByte() || buf[1] != 0x4D.toByte()) return null
        val large = buf[2].toInt() and 0xFF
        val small = buf[3].toInt() and 0xFF
        return large to small
    }
}
