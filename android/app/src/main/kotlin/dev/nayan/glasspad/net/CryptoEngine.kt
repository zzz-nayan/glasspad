package dev.nayan.glasspad.net

import java.math.BigInteger
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.security.MessageDigest
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.Mac
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

data class P256Point(
    val x: BigInteger,
    val y: BigInteger,
    val isInfinity: Boolean = false,
) {
    companion object {
        val INFINITY = P256Point(BigInteger.ZERO, BigInteger.ZERO, true)
    }
}

data class Spake2ClientStart(
    val scalarX: BigInteger,
    val clientPubBytes: ByteArray,
)

data class Spake2ClientResult(
    val sessionKey: ByteArray,
    val clientProof: ByteArray,
    val expectedServerProof: ByteArray,
)

object CryptoEngine {
    const val ENC_HEADER_LEN = 16
    const val AES_GCM_TAG_LEN = 16
    val ENC_MAGIC = byteArrayOf(0x47.toByte(), 0x45.toByte())
    val DIR_P2PC = byteArrayOf('P'.code.toByte(), '2'.code.toByte(), 'P'.code.toByte(), 'C'.code.toByte())
    val DIR_PC2P = byteArrayOf('P'.code.toByte(), 'C'.code.toByte(), '2'.code.toByte(), 'P'.code.toByte())

    private val rng = SecureRandom()

    // NIST P-256 (secp256r1) curve constants
    internal val P256_P = BigInteger("ffffffff00000001000000000000000000000000ffffffffffffffffffffffff", 16)
    internal val P256_B = BigInteger("5ac635d8aa3a93e7b3ebbd55769886bc651d06b0cc53b0f63bce3c3e27d2604b", 16)
    internal val P256_N = BigInteger("ffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc632551", 16)
    internal val P256_G = P256Point(
        BigInteger("6b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296", 16),
        BigInteger("4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5", 16),
    )

    // RFC 9382 SPAKE2 P-256 fixed generator blinding points M and N
    internal val SPAKE2_M = P256Point(
        BigInteger("886e2f97ace46e55ba9dd7242579f2993b64e16ef3dcab95afd497333d8fa12f", 16),
        BigInteger("5ff355163e43ce224e0b0e65ff02ac8e5c7be09419c785e0ca547d55a12e2d20", 16),
    )
    internal val SPAKE2_N = P256Point(
        BigInteger("d8bbd6c639c62937b04d997f38c3770719c629d7014d49a24b4f98baa1292b49", 16),
        BigInteger("07d60aa6bfade45008a636337f5168c64d9bd36034808cd564490b1e656edbe7", 16),
    )

    private val TWO = BigInteger.valueOf(2)
    private val THREE = BigInteger.valueOf(3)
    private val FOUR = BigInteger.valueOf(4)
    private val EIGHT = BigInteger.valueOf(8)

    private data class JacPoint(val x: BigInteger, val y: BigInteger, val z: BigInteger) {
        companion object {
            val INFINITY = JacPoint(BigInteger.ONE, BigInteger.ONE, BigInteger.ZERO)
        }
    }

    fun randomNonce16(): ByteArray {
        val out = ByteArray(16)
        rng.nextBytes(out)
        return out
    }

    internal fun isPointOnCurve(pt: P256Point): Boolean {
        if (pt.isInfinity) return false
        if (pt.x < BigInteger.ZERO || pt.x >= P256_P) return false
        if (pt.y < BigInteger.ZERO || pt.y >= P256_P) return false
        val lhs = pt.y.multiply(pt.y).mod(P256_P)
        val rhs = pt.x.pow(3).subtract(THREE.multiply(pt.x)).add(P256_B).mod(P256_P)
        return lhs == rhs
    }

    internal fun encodeUncompressedSec1(pt: P256Point): ByteArray {
        require(!pt.isInfinity) { "Cannot encode identity point" }
        val xb = bigIntToFixed32(pt.x)
        val yb = bigIntToFixed32(pt.y)
        return byteArrayOf(0x04) + xb + yb
    }

    internal fun parseSec1Point(sec1: ByteArray): P256Point {
        if (sec1.size == 65 && sec1[0] == 0x04.toByte()) {
            val pt = P256Point(
                BigInteger(1, sec1.copyOfRange(1, 33)),
                BigInteger(1, sec1.copyOfRange(33, 65)),
            )
            require(isPointOnCurve(pt)) { "Point not on P-256 curve" }
            return pt
        }
        if (sec1.size == 33 && (sec1[0] == 0x02.toByte() || sec1[0] == 0x03.toByte())) {
            val x = BigInteger(1, sec1.copyOfRange(1, 33))
            require(x >= BigInteger.ZERO && x < P256_P) { "Compressed X out of range" }
            val rhs = x.pow(3).subtract(THREE.multiply(x)).add(P256_B).mod(P256_P)
            val exp = P256_P.add(BigInteger.ONE).shiftRight(2) // (p + 1) / 4 since p % 4 == 3
            var y = rhs.modPow(exp, P256_P)
            val wantOdd = sec1[0] == 0x03.toByte()
            if (y.testBit(0) != wantOdd) {
                y = P256_P.subtract(y)
            }
            val pt = P256Point(x, y)
            require(isPointOnCurve(pt)) { "Decompressed point not on P-256 curve" }
            return pt
        }
        throw IllegalArgumentException("Invalid SEC1 P-256 point encoding")
    }

    private fun toJac(pt: P256Point): JacPoint =
        if (pt.isInfinity) JacPoint.INFINITY else JacPoint(pt.x, pt.y, BigInteger.ONE)

    private fun toAffine(pt: JacPoint): P256Point {
        if (pt.z == BigInteger.ZERO) return P256Point.INFINITY
        val zInv = pt.z.modInverse(P256_P)
        val zInv2 = zInv.multiply(zInv).mod(P256_P)
        val zInv3 = zInv2.multiply(zInv).mod(P256_P)
        return P256Point(
            pt.x.multiply(zInv2).mod(P256_P),
            pt.y.multiply(zInv3).mod(P256_P),
        )
    }

    private fun jacDouble(p: JacPoint): JacPoint {
        if (p.z == BigInteger.ZERO || p.y == BigInteger.ZERO) return JacPoint.INFINITY
        val delta = p.z.multiply(p.z).mod(P256_P)
        val gamma = p.y.multiply(p.y).mod(P256_P)
        val beta = p.x.multiply(gamma).mod(P256_P)
        val alpha = THREE.multiply(p.x.subtract(delta)).multiply(p.x.add(delta)).mod(P256_P)
        val x3 = alpha.multiply(alpha).subtract(EIGHT.multiply(beta)).mod(P256_P)
        val yPlusZ = p.y.add(p.z)
        val z3 = yPlusZ.multiply(yPlusZ).subtract(gamma).subtract(delta).mod(P256_P)
        val y3 = alpha.multiply(FOUR.multiply(beta).subtract(x3))
            .subtract(EIGHT.multiply(gamma.multiply(gamma)))
            .mod(P256_P)
        return JacPoint(x3, y3, z3)
    }

    private fun jacAdd(p: JacPoint, q: JacPoint): JacPoint {
        if (p.z == BigInteger.ZERO) return q
        if (q.z == BigInteger.ZERO) return p
        val z1z1 = p.z.multiply(p.z).mod(P256_P)
        val z2z2 = q.z.multiply(q.z).mod(P256_P)
        val u1 = p.x.multiply(z2z2).mod(P256_P)
        val u2 = q.x.multiply(z1z1).mod(P256_P)
        val s1 = p.y.multiply(q.z).multiply(z2z2).mod(P256_P)
        val s2 = q.y.multiply(p.z).multiply(z1z1).mod(P256_P)
        if (u1 == u2) {
            return if (s1 == s2) jacDouble(p) else JacPoint.INFINITY
        }
        val h = u2.subtract(u1).mod(P256_P)
        val twoH = TWO.multiply(h)
        val i = twoH.multiply(twoH).mod(P256_P)
        val j = h.multiply(i).mod(P256_P)
        val r = TWO.multiply(s2.subtract(s1)).mod(P256_P)
        val v = u1.multiply(i).mod(P256_P)
        val x3 = r.multiply(r).subtract(j).subtract(TWO.multiply(v)).mod(P256_P)
        val y3 = r.multiply(v.subtract(x3)).subtract(TWO.multiply(s1).multiply(j)).mod(P256_P)
        val zSum = p.z.add(q.z)
        val z3 = zSum.multiply(zSum).subtract(z1z1).subtract(z2z2).multiply(h).mod(P256_P)
        return JacPoint(x3, y3, z3)
    }

    internal fun pointAdd(p: P256Point, q: P256Point): P256Point =
        toAffine(jacAdd(toJac(p), toJac(q)))

    internal fun pointNegate(p: P256Point): P256Point =
        if (p.isInfinity) p else P256Point(p.x, P256_P.subtract(p.y).mod(P256_P))

    internal fun scalarMul(pt: P256Point, k: BigInteger): P256Point {
        val kMod = k.mod(P256_N)
        if (kMod == BigInteger.ZERO || pt.isInfinity) return P256Point.INFINITY
        val base = toJac(pt)
        var acc = JacPoint.INFINITY
        for (bit in (kMod.bitLength() - 1) downTo 0) {
            acc = jacDouble(acc)
            if (kMod.testBit(bit)) {
                acc = jacAdd(acc, base)
            }
        }
        return toAffine(acc)
    }

    internal fun spake2PasswordScalar(code: String): BigInteger {
        val md = MessageDigest.getInstance("SHA-512")
        md.update("glasspad-spake2-pw-v1".toByteArray(Charsets.US_ASCII))
        md.update(code.toByteArray(Charsets.UTF_8))
        val digest = md.digest()
        val w = BigInteger(1, digest).mod(P256_N)
        return if (w == BigInteger.ZERO) BigInteger.ONE else w
    }

    private fun randomNonZeroScalar(): BigInteger {
        while (true) {
            val bytes = ByteArray(32)
            rng.nextBytes(bytes)
            val k = BigInteger(1, bytes)
            if (k >= BigInteger.ONE && k < P256_N) return k
        }
    }

    fun spake2ClientStart(code: String): Spake2ClientStart {
        val x = randomNonZeroScalar()
        return Spake2ClientStart(x, spake2ClientPubWithScalar(code, x))
    }

    internal fun spake2ClientPubWithScalar(code: String, x: BigInteger): ByteArray {
        val w = spake2PasswordScalar(code)
        val pa = pointAdd(scalarMul(P256_G, x), scalarMul(SPAKE2_M, w))
        return encodeUncompressedSec1(pa)
    }

    fun spake2ClientFinish(
        code: String,
        scalarX: BigInteger,
        clientPubBytes: ByteArray,
        serverPubBytes: ByteArray,
        deviceId: String,
        deviceName: String,
        clientNonce: ByteArray,
        serverNonce: ByteArray,
    ): Spake2ClientResult {
        val paPt = parseSec1Point(clientPubBytes)
        val paCanonical = encodeUncompressedSec1(paPt)
        val pbPt = parseSec1Point(serverPubBytes)
        val pbCanonical = encodeUncompressedSec1(pbPt)

        val w = spake2PasswordScalar(code)
        val nw = scalarMul(SPAKE2_N, w)
        val qServer = pointAdd(pbPt, pointNegate(nw))
        require(!qServer.isInfinity) { "Degenerate SPAKE2 server point" }

        val zPt = scalarMul(qServer, scalarX)
        require(!zPt.isInfinity) { "Degenerate SPAKE2 shared point" }
        val zBytes = encodeUncompressedSec1(zPt)
        val wBytes = bigIntToFixed32(w)

        val tt = java.io.ByteArrayOutputStream(512)
        appendLenPrefixed(tt, "glasspad-spake2-v1".toByteArray(Charsets.US_ASCII))
        appendLenPrefixed(tt, deviceId.toByteArray(Charsets.UTF_8))
        appendLenPrefixed(tt, deviceName.toByteArray(Charsets.UTF_8))
        appendLenPrefixed(tt, clientNonce)
        appendLenPrefixed(tt, serverNonce)
        appendLenPrefixed(tt, paCanonical)
        appendLenPrefixed(tt, pbCanonical)
        appendLenPrefixed(tt, zBytes)
        appendLenPrefixed(tt, wBytes)

        val ttHash = MessageDigest.getInstance("SHA-512").digest(tt.toByteArray())
        val ke = ttHash.copyOfRange(0, 32)
        val ka = ttHash.copyOfRange(32, 64)

        val skMd = MessageDigest.getInstance("SHA-256")
        skMd.update("glasspad-session-v2".toByteArray(Charsets.US_ASCII))
        skMd.update(ke)
        skMd.update(clientNonce)
        skMd.update(serverNonce)
        val sessionKey = skMd.digest()

        val kcaMd = MessageDigest.getInstance("SHA-256")
        kcaMd.update("glasspad-spake2-confirm-a".toByteArray(Charsets.US_ASCII))
        kcaMd.update(ka)
        val kcA = kcaMd.digest()

        val kcbMd = MessageDigest.getInstance("SHA-256")
        kcbMd.update("glasspad-spake2-confirm-b".toByteArray(Charsets.US_ASCII))
        kcbMd.update(ka)
        val kcB = kcbMd.digest()

        val cA = hmacSha256(kcA, ttHash)
        val cB = hmacSha256(kcB, ttHash)
        return Spake2ClientResult(
            sessionKey = sessionKey,
            clientProof = cA,
            expectedServerProof = cB,
        )
    }

    private fun appendLenPrefixed(out: java.io.ByteArrayOutputStream, data: ByteArray) {
        val lenBuf = ByteBuffer.allocate(8).order(ByteOrder.LITTLE_ENDIAN)
        lenBuf.putLong(data.size.toLong())
        out.write(lenBuf.array())
        out.write(data)
    }

    private fun hmacSha256(key: ByteArray, data: ByteArray): ByteArray {
        val mac = Mac.getInstance("HmacSHA256")
        mac.init(SecretKeySpec(key, "HmacSHA256"))
        return mac.doFinal(data)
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

    internal fun bigIntToFixed32(bi: BigInteger): ByteArray = toFixed32(bi.toByteArray())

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
    keyBytes: ByteArray,
) {
    private val secretKey = SecretKeySpec(keyBytes, "AES")
    private var txCounter: Long = 1L
    private var rxInitialized = false
    private var rxMaxCounter: Long = 0L
    private var rxWindow: Long = 0L

    @Synchronized
    fun encryptFrame(plaintext: ByteArray): ByteArray =
        encryptFrameWithDir(CryptoEngine.DIR_P2PC, plaintext)

    @Synchronized
    internal fun encryptFrameWithDir(dir: ByteArray, plaintext: ByteArray): ByteArray {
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

        val nonce = buildNonce(dir, counter)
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
        if (sid != sessionId ||
            cipherLen < CryptoEngine.AES_GCM_TAG_LEN ||
            len < CryptoEngine.ENC_HEADER_LEN + cipherLen
        ) {
            return null
        }

        // Read-only check first; NEVER advance replay window before AES-GCM tag verification succeeds!
        if (!isCounterAcceptable(counter)) return null

        val headerBytes = frame.copyOfRange(0, CryptoEngine.ENC_HEADER_LEN)
        val nonce = buildNonce(CryptoEngine.DIR_PC2P, counter)
        val plaintext = runCatching {
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.DECRYPT_MODE, secretKey, GCMParameterSpec(128, nonce))
            cipher.updateAAD(headerBytes)
            cipher.doFinal(frame, CryptoEngine.ENC_HEADER_LEN, cipherLen)
        }.getOrNull() ?: return null

        markCounter(counter)
        return plaintext
    }

    private fun isCounterAcceptable(counter: Long): Boolean {
        if (counter <= 0L) return false
        if (!rxInitialized) return true
        if (counter > rxMaxCounter) return true
        val diff = rxMaxCounter - counter
        if (diff >= 64L) return false
        val mask = 1L shl diff.toInt()
        return (rxWindow and mask) == 0L
    }

    private fun markCounter(counter: Long) {
        if (counter <= 0L) return
        if (!rxInitialized) {
            rxInitialized = true
            rxMaxCounter = counter
            rxWindow = 1L
            return
        }
        if (counter > rxMaxCounter) {
            val shift = counter - rxMaxCounter
            rxWindow = if (shift >= 64L) 1L else (rxWindow shl shift.toInt()) or 1L
            rxMaxCounter = counter
        } else {
            val diff = rxMaxCounter - counter
            if (diff < 64L) {
                rxWindow = rxWindow or (1L shl diff.toInt())
            }
        }
    }

    private fun buildNonce(dir: ByteArray, counter: Long): ByteArray {
        val nonce = ByteBuffer.allocate(12).order(ByteOrder.LITTLE_ENDIAN)
        nonce.put(dir)
        nonce.putLong(counter)
        return nonce.array()
    }
}
