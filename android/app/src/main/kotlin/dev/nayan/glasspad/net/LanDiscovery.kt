package dev.nayan.glasspad.net

import android.os.Handler
import android.os.Looper
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.Inet4Address
import java.net.InetAddress
import java.net.NetworkInterface
import kotlin.concurrent.thread

enum class HostSecurityMode {
    UNKNOWN,
    FREE,
    ENCRYPTED,
}

data class DiscoveredHost(
    val name: String,
    val ip: String,
    val port: Int,
    val viaUsb: Boolean = false,
    val securityMode: HostSecurityMode = HostSecurityMode.UNKNOWN,
)

object LanDiscovery {
    private const val DISCOVERY_PORT = 5556
    private val QUERY = "GLASSPAD_DISCOVER".toByteArray(Charsets.UTF_8)

    private fun isUsbIfaceName(name: String?): Boolean {
        val n = name?.lowercase().orEmpty()
        return n.startsWith("rndis") || n.startsWith("usb") || n.startsWith("ncm") || n.startsWith("ecm")
    }

    fun hasActiveUsbNetwork(): Boolean = runCatching {
        val ifaces = NetworkInterface.getNetworkInterfaces() ?: return false
        while (ifaces.hasMoreElements()) {
            val iface = ifaces.nextElement()
            if (iface.isUp && !iface.isLoopback && isUsbIfaceName(iface.name)) {
                val hasV4 = iface.interfaceAddresses.any { it.address is Inet4Address }
                if (hasV4) return true
            }
        }
        false
    }.getOrDefault(false)

    private fun usbSubnetPrefixes(): List<String> = runCatching {
        val prefixes = mutableListOf<String>()
        val ifaces = NetworkInterface.getNetworkInterfaces() ?: return emptyList()
        while (ifaces.hasMoreElements()) {
            val iface = ifaces.nextElement()
            if (!iface.isUp || iface.isLoopback || !isUsbIfaceName(iface.name)) continue
            for (addr in iface.interfaceAddresses) {
                val v4 = addr.address as? Inet4Address ?: continue
                val octets = v4.hostAddress?.split(".") ?: continue
                if (octets.size == 4) {
                    prefixes.add("${octets[0]}.${octets[1]}.${octets[2]}.")
                }
            }
        }
        prefixes
    }.getOrDefault(emptyList())

    private fun computeDirectedBroadcast(addr: Inet4Address, prefixLen: Short): InetAddress? {
        val len = prefixLen.toInt()
        if (len !in 1..30) return null
        val bytes = addr.address
        if (bytes.size != 4) return null
        val ip = ((bytes[0].toInt() and 0xFF) shl 24) or
            ((bytes[1].toInt() and 0xFF) shl 16) or
            ((bytes[2].toInt() and 0xFF) shl 8) or
            (bytes[3].toInt() and 0xFF)
        val mask = -1 shl (32 - len)
        val bcast = ip or mask.inv()
        val out = byteArrayOf(
            ((bcast ushr 24) and 0xFF).toByte(),
            ((bcast ushr 16) and 0xFF).toByte(),
            ((bcast ushr 8) and 0xFF).toByte(),
            (bcast and 0xFF).toByte(),
        )
        return runCatching { InetAddress.getByAddress(out) }.getOrNull()
    }

    private fun collectTargets(unicastHost: String?): Set<InetAddress> {
        val targets = linkedSetOf<InetAddress>()
        try {
            targets.add(InetAddress.getByName("255.255.255.255"))
        } catch (_: Throwable) {}
        try {
            val ifaces = NetworkInterface.getNetworkInterfaces()
            while (ifaces != null && ifaces.hasMoreElements()) {
                val iface = ifaces.nextElement()
                if (!iface.isUp || iface.isLoopback) continue
                for (addr in iface.interfaceAddresses) {
                    val v4 = addr.address as? Inet4Address ?: continue
                    val bcast = addr.broadcast ?: computeDirectedBroadcast(v4, addr.networkPrefixLength)
                    if (bcast != null) targets.add(bcast)
                }
            }
        } catch (_: Throwable) {}

        val extra = unicastHost?.trim().orEmpty()
        if (extra.isNotEmpty()) {
            try {
                targets.add(InetAddress.getByName(extra))
            } catch (_: Throwable) {}
        }
        return targets
    }

    fun scan(unicastHost: String? = null, onResult: (List<DiscoveredHost>) -> Unit) {
        thread(isDaemon = true, name = "glasspad-discovery") {
            val found = linkedMapOf<String, DiscoveredHost>()
            val usbPrefixes = usbSubnetPrefixes()
            try {
                val socket = DatagramSocket()
                socket.broadcast = true
                socket.soTimeout = 180

                val targets = collectTargets(unicastHost)
                val buf = ByteArray(256)
                val pkt = DatagramPacket(buf, buf.size)
                val startMs = System.currentTimeMillis()
                val deadline = startMs + 900L
                var nextBurstAt = startMs
                var burstsSent = 0

                while (System.currentTimeMillis() < deadline) {
                    val now = System.currentTimeMillis()
                    if (burstsSent < 3 && now >= nextBurstAt) {
                        for (target in targets) {
                            try {
                                socket.send(DatagramPacket(QUERY, QUERY.size, target, DISCOVERY_PORT))
                            } catch (_: Throwable) {}
                        }
                        burstsSent++
                        nextBurstAt = now + 160L
                    }

                    pkt.length = buf.size
                    val received = try {
                        socket.receive(pkt)
                        true
                    } catch (_: Throwable) {
                        false
                    }
                    if (!received) continue

                    val msg = String(buf, 0, pkt.length, Charsets.UTF_8)
                    val ip = pkt.address.hostAddress ?: continue
                    val isUsb = usbPrefixes.any { ip.startsWith(it) }
                    val parsed = PacketEncoder.parseDiscoveryReply(msg, ip, isUsb)
                    if (parsed != null) {
                        found[ip] = parsed
                    }
                }
                socket.close()
            } catch (_: Throwable) {}

            val results = found.values.toList()
            val posted = runCatching {
                val looper = Looper.getMainLooper()
                if (looper != null && Thread.currentThread() != looper.thread) {
                    Handler(looper).post { onResult(results) }
                    true
                } else {
                    false
                }
            }.getOrDefault(false)
            if (!posted) {
                onResult(results)
            }
        }
    }
}
