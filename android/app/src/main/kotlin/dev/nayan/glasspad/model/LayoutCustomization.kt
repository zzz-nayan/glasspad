package dev.nayan.glasspad.model

import org.json.JSONObject

enum class EditableControl(val label: String) {
    DPAD("D-PAD"),
    LEFT_STICK("LEFT STICK"),
    FACE_BUTTONS("FACE BUTTONS"),
    RIGHT_STICK("RIGHT STICK"),
    TOUCHPAD("TOUCHPAD"),
    LEFT_SHOULDERS("L1 / L2"),
    RIGHT_SHOULDERS("R1 / R2"),
    CENTER_BAR("MENU BAR"),
    PADDLES("BACK PADDLES"),
}

data class ControlTransform(
    val offsetX: Float = 0f, // dp
    val offsetY: Float = 0f, // dp
    val scale: Float = 1f,   // 0.70f .. 1.35f
    val alpha: Float = 1f,   // 0.10f .. 1.00f
) {
    fun clamped(): ControlTransform = ControlTransform(
        offsetX = offsetX.coerceIn(-220f, 220f),
        offsetY = offsetY.coerceIn(-160f, 160f),
        scale = scale.coerceIn(0.70f, 1.35f),
        alpha = alpha.coerceIn(0.10f, 1.0f),
    )
}

data class CustomLayoutConfig(
    val controls: Map<EditableControl, ControlTransform> = emptyMap(),
) {
    fun of(control: EditableControl): ControlTransform = controls[control] ?: ControlTransform()

    fun withControl(control: EditableControl, transform: ControlTransform): CustomLayoutConfig {
        val next = controls.toMutableMap()
        next[control] = transform.clamped()
        return CustomLayoutConfig(next)
    }

    fun toJson(): String {
        val root = JSONObject()
        for ((ctrl, t) in controls) {
            val obj = JSONObject()
            obj.put("x", t.offsetX.toDouble())
            obj.put("y", t.offsetY.toDouble())
            obj.put("s", t.scale.toDouble())
            obj.put("a", t.alpha.toDouble())
            root.put(ctrl.name, obj)
        }
        return root.toString()
    }

    companion object {
        fun fromJson(raw: String?): CustomLayoutConfig {
            if (raw.isNullOrBlank()) return CustomLayoutConfig()
            return runCatching {
                val root = JSONObject(raw)
                val map = mutableMapOf<EditableControl, ControlTransform>()
                for (ctrl in EditableControl.entries) {
                    val obj = root.optJSONObject(ctrl.name) ?: continue
                    map[ctrl] = ControlTransform(
                        offsetX = obj.optDouble("x", 0.0).toFloat(),
                        offsetY = obj.optDouble("y", 0.0).toFloat(),
                        scale = obj.optDouble("s", 1.0).toFloat(),
                        alpha = obj.optDouble("a", 1.0).toFloat(),
                    ).clamped()
                }
                CustomLayoutConfig(map)
            }.getOrDefault(CustomLayoutConfig())
        }
    }
}
