package dev.nayan.glasspad.storage

import android.content.Context
import android.os.Build
import dev.nayan.glasspad.model.ControllerLayouts
import dev.nayan.glasspad.model.CustomLayoutConfig
import dev.nayan.glasspad.net.TransportMode
import java.util.UUID

enum class TriggerTension(val label: String, val exponent: Float) {
    LOOSE("LOOSE", 0.55f),
    NORMAL("NORMAL", 1.00f),
    TIGHT("TIGHT", 2.15f);

    fun next(): TriggerTension = when (this) {
        LOOSE -> NORMAL
        NORMAL -> TIGHT
        TIGHT -> LOOSE
    }
}

class SettingsStore(context: Context) {
    private val prefs = context.getSharedPreferences("glasspad_prefs", Context.MODE_PRIVATE)

    fun loadHost(): String = prefs.getString("host", "") ?: ""
    fun loadPort(): Int = prefs.getInt("port", 5555).coerceIn(1, 65535)
    fun loadTransportMode(): TransportMode {
        val raw = prefs.getString("transport", TransportMode.UDP.name)
        return runCatching { TransportMode.valueOf(raw ?: TransportMode.UDP.name) }
            .getOrDefault(TransportMode.UDP)
    }

    fun loadLayoutId(): String = prefs.getString("layout_id", ControllerLayouts.Ps5.id) ?: ControllerLayouts.Ps5.id

    fun loadTriggerTensionEnabled(): Boolean = prefs.getBoolean("trigger_tension_enabled", true)

    fun saveTriggerTensionEnabled(enabled: Boolean) {
        prefs.edit().putBoolean("trigger_tension_enabled", enabled).apply()
    }

    fun loadGyroEnabled(): Boolean = prefs.getBoolean("gyro_enabled", false)

    fun saveGyroEnabled(enabled: Boolean) {
        prefs.edit().putBoolean("gyro_enabled", enabled).apply()
    }

    fun loadPaddlesEnabled(): Boolean = prefs.getBoolean("paddles_enabled", false)

    fun savePaddlesEnabled(enabled: Boolean) {
        prefs.edit().putBoolean("paddles_enabled", enabled).apply()
    }

    fun loadHapticsEnabled(): Boolean = prefs.getBoolean("haptics_enabled", true)

    fun saveHapticsEnabled(enabled: Boolean) {
        prefs.edit().putBoolean("haptics_enabled", enabled).apply()
    }

    fun loadButtonOpacity(): Float = prefs.getFloat("button_opacity", 1.0f).coerceIn(0.10f, 1.0f)

    fun saveButtonOpacity(opacity: Float) {
        prefs.edit().putFloat("button_opacity", opacity.coerceIn(0.10f, 1.0f)).apply()
    }

    fun loadCustomLayout(layoutId: String): CustomLayoutConfig =
        CustomLayoutConfig.fromJson(prefs.getString("custom_layout_$layoutId", null))

    fun saveCustomLayout(layoutId: String, config: CustomLayoutConfig) {
        prefs.edit().putString("custom_layout_$layoutId", config.toJson()).apply()
    }

    fun clearCustomLayout(layoutId: String) {
        prefs.edit().remove("custom_layout_$layoutId").apply()
    }

    fun loadOrCreateDeviceId(): String {
        val existing = prefs.getString("device_id", null)
        if (!existing.isNullOrBlank()) return existing
        val generated = "gp-" + UUID.randomUUID().toString().replace("-", "").take(16)
        prefs.edit().putString("device_id", generated).apply()
        return generated
    }

    fun deviceDisplayName(): String {
        val brand = Build.MANUFACTURER?.trim().orEmpty()
        val model = Build.MODEL?.trim().orEmpty()
        val combined = when {
            model.isEmpty() -> "Android Phone"
            brand.isNotEmpty() && !model.startsWith(brand, ignoreCase = true) -> "$brand $model"
            else -> model
        }
        val cleaned = buildString(combined.length.coerceAtMost(40)) {
            var prevSpace = true
            for (ch in combined) {
                if (Character.isISOControl(ch) || Character.getType(ch) == Character.FORMAT.toInt()) {
                    continue
                }
                if (ch.isWhitespace()) {
                    if (!prevSpace) {
                        append(' ')
                        prevSpace = true
                    }
                } else {
                    append(ch)
                    prevSpace = false
                }
                if (length >= 40) break
            }
        }.trim()
        return cleaned.ifEmpty { "Android Phone" }
    }

    fun loadSessionKeyHex(hostKey: String): String? =
        prefs.getString("key_${hostKey.trim()}", null)

    fun saveSessionKeyHex(hostKey: String, hex: String) {
        prefs.edit().putString("key_${hostKey.trim()}", hex).apply()
    }

    fun clearSessionKey(hostKey: String) {
        prefs.edit().remove("key_${hostKey.trim()}").apply()
    }

    fun saveConnection(host: String, port: Int, mode: TransportMode) {
        prefs.edit()
            .putString("host", host)
            .putInt("port", port)
            .putString("transport", mode.name)
            .apply()
    }

    fun saveLayoutId(layoutId: String) {
        prefs.edit().putString("layout_id", layoutId).apply()
    }

    fun saveTriggerTension(tension: TriggerTension) {
        prefs.edit().putString("trigger_tension", tension.name).apply()
    }
}
