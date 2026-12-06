package dev.nayan.glasspad.net

import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.Inet4Address
import java.net.InetAddress
import java.net.NetworkInterface
import kotlin.concurrent.thread

data class DiscoveredHost(
    val name: String,
    val ip: String,
    val port: Int,
    val viaUsb: Boolean = false,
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

    fun scan(onResult: (List<DiscoveredHost>) -> Unit) {
        thread(isDaemon = true, name = "glasspad-discovery") {
            val found = linkedMapOf<String, DiscoveredHost>()
            val usbPrefixes = usbSubnetPrefixes()
            runCatching {
                val socket = DatagramSocket()
                socket.broadcast = true
                socket.soTimeout = 250

                val targets = mutableSetOf(InetAddress.getByName("255.255.255.255"))
                runCatching {
                    val ifaces = NetworkInterface.getNetworkInterfaces()
                    while (ifaces.hasMoreElements()) {
                        val iface = ifaces.nextElement()
                        if (!iface.isUp || iface.isLoopback) continue
                        for (addr in iface.interfaceAddresses) {
                            if (addr.address is Inet4Address) {
                                addr.broadcast?.let { targets.add(it) }
                            }
                        }
                    }
                }

                for (target in targets) {
                    runCatching {
                        socket.send(DatagramPacket(QUERY, QUERY.size, target, DISCOVERY_PORT))
                    }
                }

                val deadline = System.currentTimeMillis() + 700L
                val buf = ByteArray(256)
                val pkt = DatagramPacket(buf, buf.size)
                while (System.currentTimeMillis() < deadline) {
                    val ok = runCatching {
                        socket.receive(pkt)
                        true
                    }.getOrDefault(false)
                    if (!ok) continue

                    val msg = String(buf, 0, pkt.length, Charsets.UTF_8)
                    val parts = msg.split("|")
                    if (parts.size >= 3 && parts[0] == "GLASSPAD") {
                        val ip = pkt.address.hostAddress ?: continue
                        val port = parts[2].toIntOrNull() ?: 5555
                        val isUsb = usbPrefixes.any { ip.startsWith(it) }
                        found[ip] = DiscoveredHost(name = parts[1], ip = ip, port = port, viaUsb = isUsb)
                    }
                }
                socket.close()
            }
            onResult(found.values.toList())
        }
    }
}
