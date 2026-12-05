# Glasspad Release R8 / ProGuard Rules

# Keep ZXing QR decoding classes
-keep class com.google.zxing.** { *; }
-dontwarn com.google.zxing.**

# Keep CameraX classes
-keep class androidx.camera.** { *; }
-dontwarn androidx.camera.**
