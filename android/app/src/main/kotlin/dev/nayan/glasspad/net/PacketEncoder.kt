package dev.nayan.glasspad.net

import dev.nayan.glasspad.model.GamepadState
import org.json.JSONObject
import java.net.URI
import java.net.URLDecoder
import java.nio.ByteBuffer
import java.nio.ByteOrder

data class ParsedPairUri(
    val host: String?,
    val port: Int?,
    val code: String,
)

object PacketEncoder {
    const val INPUT_PACKET_LEN = 16
    const val RUMBLE_PACKET_LEN = 4
    const val HANDSHAKE_PACKET_LEN = 8
    const val TOUCHPAD_PACKET_LEN = 10
    const val EXTRA_BUTTONS_PACKET_LEN = 6
    const val IMU_PACKET_LEN = 18
    const val EXT_KIND_AUTH: Byte = 0x10
    const val MAX_AUTH_JSON_LEN = 4096

    fun encodeHandshake(targetHint: Byte, features: Short = 0): ByteArray {
        val buf = ByteBuffer.allocate(HANDSHAKE_PACKET_LEN).order(ByteOrder.LITTLE_ENDIAN)
        buf.put(0x47.toByte())
        buf.put(0x50.toByte())
        buf.put(0x01.toByte())
        buf.put(0x03.toByte())
        buf.put(0x01.toByte())
        buf.put(targetHint)
        buf.putShort(features)
        return buf.array()
    }

    fun encodeTouchpad(
        active: Boolean,
        clicked: Boolean,
        trackingId: Int,
        x: Int,
        y: Int,
    ): ByteArray {
        val flags = (if (active) 0x01 else 0) or (if (clicked) 0x02 else 0)
        val buf = ByteBuffer.allocate(TOUCHPAD_PACKET_LEN).order(ByteOrder.LITTLE_ENDIAN)
        buf.put(0x47.toByte())
        buf.put(0x50.toByte())
        buf.put(0x01.toByte())
        buf.put(0x04.toByte())
        buf.put(flags.toByte())
        buf.put((trackingId and 0x7F).toByte())
        buf.putShort(x.coerceIn(0, 1919).toShort())
        buf.putShort(y.coerceIn(0, 942).toShort())
        return buf.array()
    }

    fun encodeExtraButtons(paddles: Int): ByteArray {
        return byteArrayOf(
            0x47.toByte(),
            0x50.toByte(),
            0x01.toByte(),
            0x05.toByte(),
            (paddles and 0x0F).toByte(),
            0x00.toByte(),
        )
    }

    fun encodeImu(
        gx: Short,
        gy: Short,
        gz: Short,
        ax: Short,
        ay: Short,
        az: Short,
        sequence: Int,
    ): ByteArray {
        val buf = ByteBuffer.allocate(IMU_PACKET_LEN).order(ByteOrder.LITTLE_ENDIAN)
        buf.put(0x47.toByte())
        buf.put(0x50.toByte())
        buf.put(0x01.toByte())
        buf.put(0x02.toByte())
        buf.putShort(gx)
        buf.putShort(gy)
        buf.putShort(gz)
        buf.putShort(ax)
        buf.putShort(ay)
        buf.putShort(az)
        buf.putShort((sequence and 0xFFFF).toShort())
        return buf.array()
    }

    fun encodeAuthFrame(json: JSONObject): ByteArray {
        val payload = json.toString().toByteArray(Charsets.UTF_8)
        require(payload.size <= MAX_AUTH_JSON_LEN) {
            "Auth JSON payload too large: ${payload.size} > $MAX_AUTH_JSON_LEN"
        }
        val len = payload.size
        val buf = ByteBuffer.allocate(6 + len).order(ByteOrder.LITTLE_ENDIAN)
        buf.put(0x47.toByte())
        buf.put(0x50.toByte())
        buf.put(0x01.toByte())
        buf.put(EXT_KIND_AUTH)
        buf.putShort(len.toShort())
        buf.put(payload, 0, len)
        return buf.array()
    }

    fun decodeAuthFrame(buf: ByteArray, len: Int): JSONObject? {
        if (len < 6) return null
        if (buf[0] != 0x47.toByte() || buf[1] != 0x50.toByte() ||
            buf[2] != 0x01.toByte() || buf[3] != EXT_KIND_AUTH
        ) {
            return null
        }
        val jsonLen = ((buf[4].toInt() and 0xFF) or ((buf[5].toInt() and 0xFF) shl 8))
        if (jsonLen > MAX_AUTH_JSON_LEN || len != 6 + jsonLen) return null
        return runCatching {
            JSONObject(String(buf, 6, jsonLen, Charsets.UTF_8))
        }.getOrNull()
    }

    fun parsePairUri(raw: String): ParsedPairUri? {
        val trimmed = raw.trim()
        if (!trimmed.startsWith("glasspad://pair", ignoreCase = true)) {
            val digits = trimmed.filter { it.isDigit() }
            return if (digits.length == 6) ParsedPairUri(null, null, digits) else null
        }
        return runCatching {
            val qIdx = trimmed.indexOf('?')
            if (qIdx < 0) return null
            val rawQuery = trimmed.substring(qIdx + 1).substringBefore('#')
            val params = rawQuery.split("&").mapNotNull { kv ->
                val idx = kv.indexOf('=')
                if (idx <= 0) null else kv.substring(0, idx) to kv.substring(idx + 1)
            }.toMap()
            val code = params["code"]?.filter { it.isDigit() } ?: return null
            if (code.length != 6) return null
            val rawHost = params["host"]?.takeIf { it.isNotBlank() }
            val host = rawHost?.let {
                runCatching { URLDecoder.decode(it, "UTF-8") }.getOrDefault(it)
            }?.trim()?.takeIf { it.isNotBlank() }
            val port = params["port"]?.toIntOrNull()?.takeIf { it in 1..65535 }
            ParsedPairUri(host, port, code)
        }.getOrNull()
    }

    fun parseDiscoveryReply(msg: String, senderIp: String, viaUsb: Boolean): DiscoveredHost? {
        val parts = msg.trim().split("|")
        if (parts.size < 3 || parts[0] != "GLASSPAD") return null
        val name = parts[1].ifBlank { senderIp }
        val port = parts[2].toIntOrNull()?.takeIf { it in 1..65535 } ?: 5555
        val secMode = when (parts.getOrNull(3)?.trim()?.lowercase()) {
            "free", "open" -> HostSecurityMode.FREE
            "encrypted", "enc" -> HostSecurityMode.ENCRYPTED
            else -> HostSecurityMode.UNKNOWN
        }
        return DiscoveredHost(
            name = name,
            ip = senderIp,
            port = port,
            viaUsb = viaUsb,
            securityMode = secMode,
        )
    }

    fun optCleanString(json: JSONObject, key: String): String? {
        if (json.isNull(key)) return null
        val raw = json.optString(key, "").trim()
        return raw.takeIf { it.isNotEmpty() && !it.equals("null", ignoreCase = true) }
    }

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
