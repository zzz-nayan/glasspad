package dev.nayan.glasspad.ui.components

import android.Manifest
import android.content.Context
import android.content.ContextWrapper
import android.content.pm.PackageManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.core.content.ContextCompat
import androidx.lifecycle.LifecycleOwner
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader
import dev.nayan.glasspad.net.PacketEncoder
import dev.nayan.glasspad.ui.theme.GlasspadColors
import dev.nayan.glasspad.ui.theme.beigeLeatherSurface
import dev.nayan.glasspad.ui.theme.glassSurface
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

@Composable
fun QrScannerDialog(
    onScanned: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    val context = LocalContext.current
    var hasPermission by remember {
        mutableStateOf(
            ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) ==
                PackageManager.PERMISSION_GRANTED,
        )
    }
    var permissionDenied by remember { mutableStateOf(false) }

    val permissionLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.RequestPermission(),
    ) { granted ->
        hasPermission = granted
        permissionDenied = !granted
    }

    LaunchedEffect(Unit) {
        if (!hasPermission) {
            permissionLauncher.launch(Manifest.permission.CAMERA)
        }
    }

    Dialog(onDismissRequest = onDismiss) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .glassSurface(RoundedCornerShape(18.dp), fill = GlasspadColors.CharcoalDeep)
                .padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = "SCAN PC QR CODE",
                    color = GlasspadColors.TextPrimary,
                    fontFamily = FontFamily.Monospace,
                    fontSize = 14.sp,
                    fontWeight = FontWeight.Bold,
                )
                Text(
                    text = "CLOSE",
                    color = GlasspadColors.TextMuted,
                    fontFamily = FontFamily.Monospace,
                    fontSize = 11.sp,
                    modifier = Modifier
                        .clip(RoundedCornerShape(50))
                        .clickable(onClick = onDismiss)
                        .padding(horizontal = 8.dp, vertical = 4.dp),
                )
            }

            if (hasPermission) {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .aspectRatio(1f)
                        .clip(RoundedCornerShape(14.dp))
                        .background(GlasspadColors.Charcoal),
                ) {
                    CameraQrPreview(
                        onCodeDetected = onScanned,
                        modifier = Modifier.fillMaxSize(),
                    )

                    // Minimal corner reticle overlay
                    Canvas(modifier = Modifier.fillMaxSize()) {
                        val inset = size.minDimension * 0.16f
                        val len = size.minDimension * 0.12f
                        val stroke = 3.5.dp.toPx()
                        val col = GlasspadColors.SignalOrange

                        // Top-left
                        drawLine(col, Offset(inset, inset), Offset(inset + len, inset), stroke, StrokeCap.Round)
                        drawLine(col, Offset(inset, inset), Offset(inset, inset + len), stroke, StrokeCap.Round)
                        // Top-right
                        drawLine(col, Offset(size.width - inset, inset), Offset(size.width - inset - len, inset), stroke, StrokeCap.Round)
                        drawLine(col, Offset(size.width - inset, inset), Offset(size.width - inset, inset + len), stroke, StrokeCap.Round)
                        // Bottom-left
                        drawLine(col, Offset(inset, size.height - inset), Offset(inset + len, size.height - inset), stroke, StrokeCap.Round)
                        drawLine(col, Offset(inset, size.height - inset), Offset(inset, size.height - inset - len), stroke, StrokeCap.Round)
                        // Bottom-right
                        drawLine(col, Offset(size.width - inset, size.height - inset), Offset(size.width - inset - len, size.height - inset), stroke, StrokeCap.Round)
                        drawLine(col, Offset(size.width - inset, size.height - inset), Offset(size.width - inset, size.height - inset - len), stroke, StrokeCap.Round)
                    }
                }

                Text(
                    text = "Point camera at the QR code in Glasspad Settings or CLI.",
                    color = GlasspadColors.TextMuted,
                    fontSize = 11.sp,
                    lineHeight = 15.sp,
                )
            } else {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .glassSurface(RoundedCornerShape(12.dp))
                        .padding(14.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Text(
                        text = if (permissionDenied) {
                            "Camera permission was denied. Grant Camera permission to scan the QR code, or enter the 6-digit code manually."
                        } else {
                            "Waiting for camera permission..."
                        },
                        color = GlasspadColors.TextMuted,
                        fontSize = 12.sp,
                        lineHeight = 16.sp,
                    )
                    if (permissionDenied) {
                        Row(
                            modifier = Modifier
                                .beigeLeatherSurface(RoundedCornerShape(50))
                                .clickable { permissionLauncher.launch(Manifest.permission.CAMERA) }
                                .padding(horizontal = 14.dp, vertical = 8.dp),
                        ) {
                            Text(
                                text = "ALLOW CAMERA",
                                color = GlasspadColors.LeatherInk,
                                fontFamily = FontFamily.Monospace,
                                fontSize = 11.sp,
                                fontWeight = FontWeight.Bold,
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun CameraQrPreview(
    onCodeDetected: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val lifecycleOwner = remember(context) { context.findLifecycleOwner() }
    val previewView = remember {
        PreviewView(context).apply {
            scaleType = PreviewView.ScaleType.FILL_CENTER
        }
    }
    val handled = remember { AtomicBoolean(false) }

    DisposableEffect(lifecycleOwner) {
        val executor = Executors.newSingleThreadExecutor()
        val future = ProcessCameraProvider.getInstance(context)
        val mainExecutor = ContextCompat.getMainExecutor(context)

        future.addListener(
            {
                val provider = runCatching { future.get() }.getOrNull() ?: return@addListener
                val preview = Preview.Builder().build().also {
                    it.surfaceProvider = previewView.surfaceProvider
                }
                val analysis = ImageAnalysis.Builder()
                    .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                    .build()

                val reader = QRCodeReader()
                val hints = mapOf(DecodeHintType.TRY_HARDER to true)
                var frameCount = 0

                analysis.setAnalyzer(executor) { imageProxy ->
                    if (handled.get()) {
                        imageProxy.close()
                        return@setAnalyzer
                    }
                    val invert = (frameCount++ % 2) == 1
                    val decoded = decodeQrFromImage(imageProxy, reader, hints, invert)
                    imageProxy.close()

                    if (decoded != null && PacketEncoder.parsePairUri(decoded) != null) {
                        if (handled.compareAndSet(false, true)) {
                            mainExecutor.execute { onCodeDetected(decoded) }
                        }
                    }
                }

                runCatching {
                    provider.unbindAll()
                    if (lifecycleOwner != null) {
                        provider.bindToLifecycle(
                            lifecycleOwner,
                            CameraSelector.DEFAULT_BACK_CAMERA,
                            preview,
                            analysis,
                        )
                    }
                }
            },
            mainExecutor,
        )

        onDispose {
            runCatching { future.get().unbindAll() }
            executor.shutdown()
        }
    }

    AndroidView(
        factory = { previewView },
        modifier = modifier,
    )
}

private fun decodeQrFromImage(
    imageProxy: ImageProxy,
    reader: QRCodeReader,
    hints: Map<DecodeHintType, Any>,
    tryInvert: Boolean,
): String? {
    val plane = imageProxy.planes.firstOrNull() ?: return null
    val buffer = plane.buffer
    val data = ByteArray(buffer.remaining())
    buffer.get(data)

    val rowStride = plane.rowStride
    val width = imageProxy.width
    val height = imageProxy.height
    val source = PlanarYUVLuminanceSource(
        data,
        rowStride,
        height,
        0,
        0,
        width.coerceAtMost(rowStride),
        height,
        false,
    )

    val normal = runCatching {
        reader.decode(BinaryBitmap(HybridBinarizer(source)), hints).text
    }.getOrNull()
    reader.reset()
    if (normal != null) return normal

    if (tryInvert) {
        val inverted = runCatching {
            reader.decode(BinaryBitmap(HybridBinarizer(source.invert())), hints).text
        }.getOrNull()
        reader.reset()
        if (inverted != null) return inverted
    }
    return null
}

private tailrec fun Context.findLifecycleOwner(): LifecycleOwner? = when (this) {
    is LifecycleOwner -> this
    is ContextWrapper -> baseContext.findLifecycleOwner()
    else -> null
}
