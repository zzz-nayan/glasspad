package dev.nayan.glasspad.net

import java.math.BigInteger
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.security.KeyFactory
import java.security.KeyPair
import java.security.KeyPairGenerator
import java.security.MessageDigest
import java.security.SecureRandom
import java.security.interfaces.ECPublicKey
import java.security.spec.ECGenParameterSpec
import java.security.spec.ECPoint
import java.security.spec.ECPublicKeySpec
import javax.crypto.Cipher
import javax.crypto.KeyAgreement
import javax.crypto.Mac
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

object CryptoEngine {
    const val ENC_HEADER_LEN = 16
    const val AES_GCM_TAG_LEN = 16
    val ENC_MAGIC = byteArrayOf(0x47.toByte(), 0x45.toByte())
    val DIR_P2PC = byteArrayOf('P'.code.toByte(), '2'.code.toByte(), 'P'.code.toByte(), 'C'.code.toByte())
    val DIR_PC2P = byteArrayOf('P'.code.toByte(), 'C'.code.toByte(), '2'.code.toByte(), 'P'.code.toByte())

    private val rng = SecureRandom()

    fun randomNonce16(): ByteArray {
        val out = ByteArray(16)
        rng.nextBytes(out)
        return out
    }

    fun generateEphemeralP256(): KeyPair {
        val kpg = KeyPairGenerator.getInstance("EC")
        kpg.initialize(ECGenParameterSpec("secp256r1"), rng)
        return kpg.generateKeyPair()
    }

    fun publicKeyToSec1Bytes(keyPair: KeyPair): ByteArray {
        val ecPub = keyPair.public as ECPublicKey
        val x = bigIntToFixed32(ecPub.w.affineX)
        val y = bigIntToFixed32(ecPub.w.affineY)
        return byteArrayOf(0x04) + x + y
    }

    fun computeEcdhSharedSecret(keyPair: KeyPair, serverSec1: ByteArray): ByteArray {
        require(serverSec1.size == 65 && serverSec1[0] == 0x04.toByte()) {
            "Invalid server SEC1 P-256 key"
        }
        val x = BigInteger(1, serverSec1.copyOfRange(1, 33))
        val y = BigInteger(1, serverSec1.copyOfRange(33, 65))
        val params = (keyPair.public as ECPublicKey).params
        val peerSpec = ECPublicKeySpec(ECPoint(x, y), params)
        val peerPub = KeyFactory.getInstance("EC").generatePublic(peerSpec)

        val ka = KeyAgreement.getInstance("ECDH")
        ka.init(keyPair.private)
        ka.doPhase(peerPub, true)
        return toFixed32(ka.generateSecret())
    }

    fun deriveSessionKey(
        sharedSecret: ByteArray,
        clientNonce: ByteArray,
        serverNonce: ByteArray,
    ): ByteArray {
        val md = MessageDigest.getInstance("SHA-256")
        md.update(sharedSecret)
        md.update("glasspad-session-v1".toByteArray(Charsets.US_ASCII))
        md.update(clientNonce)
        md.update(serverNonce)
        return md.digest()
    }

    fun computePairCodeHmac(
        code: String,
        sharedSecret: ByteArray,
        clientNonce: ByteArray,
        serverNonce: ByteArray,
        deviceId: String,
        deviceName: String,
    ): ByteArray {
        val mac = Mac.getInstance("HmacSHA256")
        mac.init(SecretKeySpec(code.toByteArray(Charsets.UTF_8), "HmacSHA256"))
        mac.update(sharedSecret)
        mac.update(clientNonce)
        mac.update(serverNonce)
        mac.update(deviceId.toByteArray(Charsets.UTF_8))
        mac.update(deviceName.toByteArray(Charsets.UTF_8))
        return mac.doFinal()
    }

    fun computeAuthHmac(
        sessionKey: ByteArray,
        label: String,
        clientNonce: ByteArray,
        serverNonce: ByteArray,
    ): ByteArray {
        val mac = Mac.getInstance("HmacSHA256")
        mac.init(SecretKeySpec(sessionKey, "HmacSHA256"))
        mac.update(label.toByteArray(Charsets.US_ASCII))
        mac.update(clientNonce)
        mac.update(serverNonce)
        return mac.doFinal()
    }

    fun constantTimeEquals(a: ByteArray, b: ByteArray): Boolean =
        MessageDigest.isEqual(a, b)

    fun toHex(bytes: ByteArray): String {
        val hexChars = "0123456789abcdef"
        val sb = StringBuilder(bytes.size * 2)
        for (b in bytes) {
            val v = b.toInt() and 0xFF
            sb.append(hexChars[v ushr 4])
            sb.append(hexChars[v and 0x0F])
        }
        return sb.toString()
    }

    fun fromHex(hex: String): ByteArray {
        val clean = hex.trim()
        require(clean.length % 2 == 0) { "Odd hex length" }
        val out = ByteArray(clean.length / 2)
        for (i in out.indices) {
            val hi = Character.digit(clean[i * 2], 16)
            val lo = Character.digit(clean[i * 2 + 1], 16)
            require(hi >= 0 && lo >= 0) { "Invalid hex digit" }
            out[i] = ((hi shl 4) or lo).toByte()
        }
        return out
    }

    private fun bigIntToFixed32(bi: BigInteger): ByteArray = toFixed32(bi.toByteArray())

    private fun toFixed32(raw: ByteArray): ByteArray {
        if (raw.size == 32) return raw
        val out = ByteArray(32)
        if (raw.size > 32) {
            System.arraycopy(raw, raw.size - 32, out, 0, 32)
        } else {
            System.arraycopy(raw, 0, out, 32 - raw.size, raw.size)
        }
        return out
    }
}

class SessionCrypto(
    val sessionId: Int,
    private val keyBytes: ByteArray,
) {
    private val secretKey = SecretKeySpec(keyBytes, "AES")
    private var txCounter: Long = 1L
    private var rxInitialized = false
    private var rxMaxCounter: Long = 0L
    private var rxWindow: Long = 0L

    @Synchronized
    fun encryptFrame(plaintext: ByteArray): ByteArray {
        val counter = txCounter
        txCounter = (txCounter + 1L).let { if (it <= 0L) 1L else it }
        val cipherLen = plaintext.size + CryptoEngine.AES_GCM_TAG_LEN

        val header = ByteBuffer.allocate(CryptoEngine.ENC_HEADER_LEN).order(ByteOrder.LITTLE_ENDIAN)
        header.put(CryptoEngine.ENC_MAGIC[0])
        header.put(CryptoEngine.ENC_MAGIC[1])
        header.putInt(sessionId)
        header.putLong(counter)
        header.putShort(cipherLen.toShort())
        val headerBytes = header.array()

        val nonce = buildNonce(CryptoEngine.DIR_P2PC, counter)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, secretKey, GCMParameterSpec(128, nonce))
        cipher.updateAAD(headerBytes)
        val ct = cipher.doFinal(plaintext)

        return headerBytes + ct
    }

    @Synchronized
    fun decryptFrame(frame: ByteArray, len: Int): ByteArray? {
        if (len < CryptoEngine.ENC_HEADER_LEN + CryptoEngine.AES_GCM_TAG_LEN) return null
        if (frame[0] != CryptoEngine.ENC_MAGIC[0] || frame[1] != CryptoEngine.ENC_MAGIC[1]) return null

        val bb = ByteBuffer.wrap(frame, 0, CryptoEngine.ENC_HEADER_LEN).order(ByteOrder.LITTLE_ENDIAN)
        bb.position(2)
        val sid = bb.int
        val counter = bb.long
        val cipherLen = bb.short.toInt() and 0xFFFF
        if (sid != sessionId || len < CryptoEngine.ENC_HEADER_LEN + cipherLen) return null
        if (!acceptCounter(counter)) return null

        val headerBytes = frame.copyOfRange(0, CryptoEngine.ENC_HEADER_LEN)
        val nonce = buildNonce(CryptoEngine.DIR_PC2P, counter)
        return runCatching {
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.DECRYPT_MODE, secretKey, GCMParameterSpec(128, nonce))
            cipher.updateAAD(headerBytes)
            cipher.doFinal(frame, CryptoEngine.ENC_HEADER_LEN, cipherLen)
        }.getOrNull()
    }

    private fun acceptCounter(counter: Long): Boolean {
        if (counter <= 0L) return false
        if (!rxInitialized) {
            rxInitialized = true
            rxMaxCounter = counter
            rxWindow = 1L
            return true
        }
        return if (counter > rxMaxCounter) {
            val shift = counter - rxMaxCounter
            rxWindow = if (shift >= 64L) 1L else (rxWindow shl shift.toInt()) or 1L
            rxMaxCounter = counter
            true
        } else {
            val diff = rxMaxCounter - counter
            if (diff >= 64L) return false
            val mask = 1L shl diff.toInt()
            if ((rxWindow and mask) != 0L) return false
            rxWindow = rxWindow or mask
            true
        }
    }

    private fun buildNonce(dir: ByteArray, counter: Long): ByteArray {
        val nonce = ByteBuffer.allocate(12).order(ByteOrder.LITTLE_ENDIAN)
        nonce.put(dir)
        nonce.putLong(counter)
        return nonce.array()
    }
}
