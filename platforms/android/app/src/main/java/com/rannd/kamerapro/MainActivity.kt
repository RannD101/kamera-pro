package com.rannd.kamerapro

import android.Manifest
import android.app.Activity
import android.content.ContentValues
import android.content.pm.PackageManager
import android.graphics.ImageFormat
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraDevice
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CameraMetadata
import android.hardware.camera2.CaptureFailure
import android.hardware.camera2.CaptureRequest
import android.hardware.camera2.TotalCaptureResult
import android.media.ImageReader
import android.media.MediaScannerConnection
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.provider.MediaStore
import android.util.Size
import android.view.Surface
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.View
import android.widget.AdapterView
import android.widget.ArrayAdapter
import android.widget.Button
import android.widget.CheckBox
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.SeekBar
import android.widget.Spinner
import android.widget.TextView
import android.widget.Toast
import java.io.File
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.math.abs
import kotlin.math.min
import kotlin.math.pow

/**
 * Layar utama Kamera Pro Android.
 *
 * Kotlin memegang Camera2 (izin, preview, capture JPEG). Setiap JPEG hasil
 * capture dikirim ke inti Rust lewat [NativeBridge.nativeProcessCapture]
 * untuk filter, grid, watermark, encode, dan metadata kredit wajib.
 */
class MainActivity : Activity(), SurfaceHolder.Callback {
    private lateinit var previewView: SurfaceView
    private lateinit var gridOverlay: GridOverlayView
    private lateinit var statusText: TextView
    private lateinit var logText: TextView
    private lateinit var logScroll: ScrollView
    private lateinit var filterSpinner: Spinner
    private lateinit var gridSpinner: Spinner
    private lateinit var overlayCheck: CheckBox
    private lateinit var watermarkCheck: CheckBox
    private lateinit var manualCheck: CheckBox
    private lateinit var flashCheck: CheckBox
    private lateinit var isoBar: SeekBar
    private lateinit var shutterBar: SeekBar
    private lateinit var isoLabel: TextView
    private lateinit var shutterLabel: TextView
    private lateinit var captureButton: Button
    private lateinit var switchButton: Button
    private lateinit var selftestButton: Button
    private lateinit var galleryButton: Button
    private lateinit var creditButton: Button
    private lateinit var aboutButton: Button

    private val filters = arrayOf("none", "mono", "sepia", "vivid", "cool", "warm", "negative")
    private val grids = arrayOf("off", "thirds", "golden", "square")
    private val isoSteps = intArrayOf(100, 200, 400, 800, 1600, 3200)

    private var lensFacing = CameraCharacteristics.LENS_FACING_BACK
    private var cameraId: String? = null
    private var cameraDevice: CameraDevice? = null
    private var captureSession: CameraCaptureSession? = null
    private var imageReader: ImageReader? = null
    private var previewSurface: Surface? = null
    private var characteristics: CameraCharacteristics? = null
    private var captureSize: Size = Size(1280, 720)
    private var previewSize: Size = Size(1280, 720)

    private var manualSupported = false
    private var flashSupported = false
    private var isoMin = 100L
    private var isoMax = 3200L
    private var exposureMinNs = 1_000_000L
    private var exposureMaxNs = 100_000_000L

    private val busy = AtomicBoolean(false)
    private var outputDir: File? = null

    private val bgThread = HandlerThread("KameraPro").apply { start() }
    private val bgHandler = Handler(bgThread.looper)
    private val mainHandler = Handler(Looper.getMainLooper())

    // ---------------------------------------------------------------------
    // Daur hidup
    // ---------------------------------------------------------------------

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_main)

        outputDir = File(getExternalFilesDir(Environment.DIRECTORY_PICTURES), "KameraPro").apply {
            mkdirs()
        }

        previewView = findViewById(R.id.preview)
        gridOverlay = findViewById(R.id.gridOverlay)
        statusText = findViewById(R.id.statusText)
        logText = findViewById(R.id.logText)
        logScroll = findViewById(R.id.logScroll)
        filterSpinner = findViewById(R.id.filterSpinner)
        gridSpinner = findViewById(R.id.gridSpinner)
        overlayCheck = findViewById(R.id.overlayCheck)
        watermarkCheck = findViewById(R.id.watermarkCheck)
        manualCheck = findViewById(R.id.manualCheck)
        flashCheck = findViewById(R.id.flashCheck)
        isoBar = findViewById(R.id.isoBar)
        shutterBar = findViewById(R.id.shutterBar)
        isoLabel = findViewById(R.id.isoLabel)
        shutterLabel = findViewById(R.id.shutterLabel)
        captureButton = findViewById(R.id.captureButton)
        switchButton = findViewById(R.id.switchButton)
        selftestButton = findViewById(R.id.selftestButton)
        galleryButton = findViewById(R.id.galleryButton)
        creditButton = findViewById(R.id.creditButton)
        aboutButton = findViewById(R.id.aboutButton)

        filterSpinner.adapter = ArrayAdapter(this, android.R.layout.simple_spinner_item, filters)
        gridSpinner.adapter = ArrayAdapter(this, android.R.layout.simple_spinner_item, grids)
        gridSpinner.onItemSelectedListener = object : AdapterView.OnItemSelectedListener {
            override fun onItemSelected(parent: AdapterView<*>?, view: View?, position: Int, id: Long) {
                gridOverlay.kind = grids[position.coerceIn(grids.indices)]
            }

            override fun onNothingSelected(parent: AdapterView<*>?) {}
        }

        manualCheck.setOnCheckedChangeListener { _, _ -> updateManualLabels(); updatePreview() }
        flashCheck.setOnCheckedChangeListener { _, _ -> updatePreview() }
        isoBar.setOnSeekBarChangeListener(seekListener { updateManualLabels() })
        shutterBar.setOnSeekBarChangeListener(seekListener { updateManualLabels() })

        captureButton.setOnClickListener { takePhoto() }
        switchButton.setOnClickListener { toggleLens() }
        selftestButton.setOnClickListener { runSelftest() }
        galleryButton.setOnClickListener { showGallery() }
        creditButton.setOnClickListener { showCredit() }
        aboutButton.setOnClickListener { showAbout() }

        previewView.holder.addCallback(this)

        statusText.text = NativeBridge.nativeVersion() + "\nMenyiapkan kamera..."
        appendLog(NativeBridge.nativeVersion())
        appendLog("Kredit: " + (NativeBridge.nativeCredit().lines().firstOrNull() ?: ""))

        updateManualLabels()
        manualCheck.isEnabled = false
        flashCheck.isEnabled = false
        isoBar.isEnabled = false
        shutterBar.isEnabled = false

        if (checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(arrayOf(Manifest.permission.CAMERA), REQ_CAMERA)
        }
    }

    override fun onDestroy() {
        closeCamera()
        bgThread.quitSafely()
        super.onDestroy()
    }

    override fun onRequestPermissionsResult(
        requestCode: Int,
        permissions: Array<out String>,
        grantResults: IntArray,
    ) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode != REQ_CAMERA) return
        if (grantResults.isNotEmpty() && grantResults[0] == PackageManager.PERMISSION_GRANTED) {
            appendLog("Izin kamera diberikan.")
            if (previewSurface?.isValid == true) openCamera()
        } else {
            appendLog("Izin kamera ditolak. Kamera tidak bisa dibuka, tapi Uji Sintetis, Galeri, dan Kredit tetap jalan.")
            statusText.text = NativeBridge.nativeVersion() + "\nIzin kamera belum diberikan."
        }
    }

    // ---------------------------------------------------------------------
    // Permukaan preview
    // ---------------------------------------------------------------------

    override fun surfaceCreated(holder: SurfaceHolder) {
        previewSurface = holder.surface
        openCamera()
    }

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {}

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        previewSurface = null
        closeCamera()
    }

    // ---------------------------------------------------------------------
    // Kamera2
    // ---------------------------------------------------------------------

    private fun openCamera() {
        if (checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(arrayOf(Manifest.permission.CAMERA), REQ_CAMERA)
            return
        }
        if (previewSurface?.isValid != true || cameraDevice != null) return

        val manager = getSystemService(CAMERA_SERVICE) as CameraManager
        val ids = try {
            manager.cameraIdList
        } catch (e: Exception) {
            appendLog("Gagal membaca daftar kamera: ${e.message}")
            emptyArray()
        }
        if (ids.isEmpty()) {
            statusText.text = NativeBridge.nativeVersion() + "\nTidak ada kamera di perangkat ini. Uji Sintetis tetap bisa dipakai."
            appendLog("Kamera: tidak ditemukan. Tekan Uji Sintetis untuk mencoba fitur.")
            return
        }

        var chosen: String? = null
        var fallback: String? = null
        for (id in ids) {
            val ch = try {
                manager.getCameraCharacteristics(id)
            } catch (e: Exception) {
                continue
            }
            if (fallback == null) fallback = id
            if (ch.get(CameraCharacteristics.LENS_FACING) == lensFacing) {
                chosen = id
                break
            }
        }
        val id = chosen ?: fallback ?: return
        val ch = try {
            manager.getCameraCharacteristics(id)
        } catch (e: Exception) {
            appendLog("Gagal membaca kemampuan kamera: ${e.message}")
            return
        }
        cameraId = id
        characteristics = ch
        readCapabilities(ch)
        chooseSizes(ch)
        try {
            manager.openCamera(id, stateCallback, bgHandler)
        } catch (e: SecurityException) {
            appendLog("Izin kamera ditolak sistem: ${e.message}")
        } catch (e: Exception) {
            appendLog("Gagal membuka kamera: ${e.message}")
        }
    }

    private fun readCapabilities(ch: CameraCharacteristics) {
        val isoRange = ch.get(CameraCharacteristics.SENSOR_INFO_SENSITIVITY_RANGE)
        val expRange = ch.get(CameraCharacteristics.SENSOR_INFO_EXPOSURE_TIME_RANGE)
        val hw = ch.get(CameraCharacteristics.INFO_SUPPORTED_HARDWARE_LEVEL)
            ?: CameraCharacteristics.INFO_SUPPORTED_HARDWARE_LEVEL_LEGACY
        val aeModes = ch.get(CameraCharacteristics.CONTROL_AE_AVAILABLE_MODES)?.toSet() ?: emptySet()

        manualSupported = isoRange != null && expRange != null &&
            hw != CameraCharacteristics.INFO_SUPPORTED_HARDWARE_LEVEL_LEGACY &&
            aeModes.contains(CaptureRequest.CONTROL_AE_MODE_OFF)
        isoMin = isoRange?.lower?.toLong() ?: 100L
        isoMax = isoRange?.upper?.toLong() ?: 3200L
        exposureMinNs = expRange?.lower ?: 1_000_000L
        exposureMaxNs = expRange?.upper ?: 100_000_000L
        flashSupported = ch.get(CameraCharacteristics.FLASH_INFO_AVAILABLE) ?: false

        manualCheck.isEnabled = manualSupported
        isoBar.isEnabled = manualSupported
        shutterBar.isEnabled = manualSupported
        flashCheck.isEnabled = flashSupported
        if (!manualSupported) manualCheck.isChecked = false
        if (!flashSupported) flashCheck.isChecked = false

        val hwName = when (hw) {
            CameraCharacteristics.INFO_SUPPORTED_HARDWARE_LEVEL_LEGACY -> "LEGACY (dasar)"
            CameraCharacteristics.INFO_SUPPORTED_HARDWARE_LEVEL_LIMITED -> "LIMITED"
            CameraCharacteristics.INFO_SUPPORTED_HARDWARE_LEVEL_FULL -> "FULL"
            CameraCharacteristics.INFO_SUPPORTED_HARDWARE_LEVEL_3 -> "LEVEL_3"
            else -> "level $hw"
        }
        val focal = ch.get(CameraCharacteristics.LENS_INFO_AVAILABLE_FOCAL_LENGTHS)
            ?.joinToString(" / ") ?: "-"
        val facing = if (lensFacing == CameraCharacteristics.LENS_FACING_FRONT) "depan" else "belakang"
        statusText.text = "${NativeBridge.nativeVersion()} | kamera $facing\n" +
            "hardware: $hwName | ISO: $isoMin..$isoMax | exposure: ${exposureMinNs / 1000}..${exposureMaxNs / 1000} us\n" +
            "flash: ${if (flashSupported) "ada" else "tidak ada"} | kontrol manual: ${if (manualSupported) "didukung" else "tidak didukung (disembunyikan)"} | f: $focal mm"
        appendLog("Kamera $facing siap. Hardlevel: $hwName, manual: $manualSupported, flash: $flashSupported")
    }

    private fun chooseSizes(ch: CameraCharacteristics) {
        val map = ch.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP) ?: return
        val jpegSizes = map.getOutputSizes(ImageFormat.JPEG) ?: emptyArray()

        // Batasi 8 MP supaya aman di perangkat kelas bawah (dekorasi RGBA di Rust).
        val maxPixels = 8_000_000L
        var best: Size? = null
        var bestPixels = 0L
        for (s in jpegSizes) {
            val px = s.width.toLong() * s.height.toLong()
            if (px <= maxPixels && px > bestPixels) {
                best = s
                bestPixels = px
            }
        }
        if (best == null) best = jpegSizes.minByOrNull { it.width.toLong() * it.height.toLong() }
        captureSize = best ?: Size(1280, 720)

        val previewSizes = map.getOutputSizes(SurfaceView::class.java) ?: emptyArray()
        val vw = if (previewView.width > 0) previewView.width else 1080
        val vh = if (previewView.height > 0) previewView.height else 1920
        val target = vw.toDouble() / vh.toDouble()
        var pBest: Size? = null
        var pScore = Double.MAX_VALUE
        for (s in previewSizes) {
            if (s.width > 1920 || s.height > 1920) continue
            val ratio = s.width.toDouble() / s.height.toDouble()
            val score = min(abs(ratio - target), abs(ratio - 1.0 / target)) * 1000.0 + abs(s.width - 1280)
            if (score < pScore) {
                pScore = score
                pBest = s
            }
        }
        previewSize = pBest ?: Size(1280, 720)
        appendLog("Ukuran capture ${captureSize.width}x${captureSize.height}, preview ${previewSize.width}x${previewSize.height}")
    }

    private val stateCallback = object : CameraDevice.StateCallback() {
        override fun onOpened(camera: CameraDevice) {
            cameraDevice = camera
            createPreviewSession(camera)
        }

        override fun onDisconnected(camera: CameraDevice) {
            appendLog("Kamera terputus.")
            camera.close()
            cameraDevice = null
        }

        override fun onError(camera: CameraDevice, error: Int) {
            appendLog("Error kamera: kode $error")
            camera.close()
            cameraDevice = null
        }
    }

    @Suppress("DEPRECATION")
    private fun createPreviewSession(camera: CameraDevice) {
        val surf = previewSurface ?: return
        closeReader()
        val reader = ImageReader.newInstance(captureSize.width, captureSize.height, ImageFormat.JPEG, 2)
        reader.setOnImageAvailableListener({ r ->
            val image = r.acquireLatestImage() ?: return@setOnImageAvailableListener
            val bytes: ByteArray
            try {
                val buffer = image.planes[0].buffer
                bytes = ByteArray(buffer.remaining())
                buffer.get(bytes)
            } finally {
                image.close()
            }
            processCaptured(bytes)
        }, bgHandler)
        imageReader = reader

        try {
            camera.createCaptureSession(
                listOf(surf, reader.surface),
                sessionCallback,
                bgHandler,
            )
        } catch (e: Exception) {
            appendLog("Gagal membuat sesi kamera: ${e.message}")
        }
    }

    private val sessionCallback = object : CameraCaptureSession.StateCallback() {
        override fun onConfigured(session: CameraCaptureSession) {
            if (cameraDevice == null) return
            captureSession = session
            updatePreview()
        }

        override fun onConfigureFailed(session: CameraCaptureSession) {
            appendLog("Gagal menyiapkan sesi preview.")
        }
    }

    private fun updatePreview() {
        val camera = cameraDevice ?: return
        val session = captureSession ?: return
        val surf = previewSurface ?: return
        try {
            val builder = camera.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW)
            builder.addTarget(surf)
            applyControls(builder, still = false)
            session.setRepeatingRequest(builder.build(), null, bgHandler)
        } catch (e: Exception) {
            appendLog("Preview gagal diperbarui: ${e.message}")
        }
    }

    private fun applyControls(builder: CaptureRequest.Builder, still: Boolean) {
        if (manualCheck.isChecked && manualSupported) {
            val iso = isoSteps[isoBar.progress.coerceIn(isoSteps.indices)].toLong()
            builder.set(CaptureRequest.CONTROL_AE_MODE, CaptureRequest.CONTROL_AE_MODE_OFF)
            builder.set(CaptureRequest.SENSOR_SENSITIVITY, iso.coerceIn(isoMin, isoMax).toInt())
            builder.set(CaptureRequest.SENSOR_EXPOSURE_TIME, shutterNs().coerceIn(exposureMinNs, exposureMaxNs))
        } else if (still && flashCheck.isChecked && flashSupported) {
            builder.set(CaptureRequest.CONTROL_AE_MODE, CaptureRequest.CONTROL_AE_MODE_ON_AUTO_FLASH)
            builder.set(CaptureRequest.FLASH_MODE, CaptureRequest.FLASH_MODE_SINGLE)
        } else {
            builder.set(CaptureRequest.CONTROL_AE_MODE, CaptureRequest.CONTROL_AE_MODE_ON)
        }
    }

    private fun jpegOrientation(): Int {
        val ch = characteristics ?: return 0
        val sensor = ch.get(CameraCharacteristics.SENSOR_ORIENTATION) ?: 0
        val degrees = when (windowManager.defaultDisplay.rotation) {
            Surface.ROTATION_90 -> 90
            Surface.ROTATION_180 -> 180
            Surface.ROTATION_270 -> 270
            else -> 0
        }
        return if (ch.get(CameraCharacteristics.LENS_FACING) == CameraCharacteristics.LENS_FACING_FRONT) {
            (sensor - degrees + 360) % 360
        } else {
            (sensor + degrees) % 360
        }
    }

    private fun closeReader() {
        val reader = imageReader
        imageReader = null
        try {
            reader?.close()
        } catch (e: Exception) {
            // sudah tertutup
        }
    }

    private fun closeCamera() {
        try {
            captureSession?.close()
        } catch (e: Exception) {
            // abaikan
        }
        captureSession = null
        try {
            cameraDevice?.close()
        } catch (e: Exception) {
            // abaikan
        }
        cameraDevice = null
        closeReader()
    }

    private fun toggleLens() {
        val manager = getSystemService(CAMERA_SERVICE) as CameraManager
        val target = if (lensFacing == CameraCharacteristics.LENS_FACING_BACK) {
            CameraCharacteristics.LENS_FACING_FRONT
        } else {
            CameraCharacteristics.LENS_FACING_BACK
        }
        val ids = try {
            manager.cameraIdList
        } catch (e: Exception) {
            emptyArray()
        }
        val available = ids.any { id ->
            try {
                manager.getCameraCharacteristics(id).get(CameraCharacteristics.LENS_FACING) == target
            } catch (e: Exception) {
                false
            }
        }
        if (!available) {
            appendLog("Lensa ${if (target == CameraCharacteristics.LENS_FACING_FRONT) "depan" else "belakang"} tidak tersedia di perangkat ini.")
            return
        }
        lensFacing = target
        closeCamera()
        openCamera()
    }

    // ---------------------------------------------------------------------
    // Ambil foto
    // ---------------------------------------------------------------------

    private fun takePhoto() {
        val camera = cameraDevice
        val session = captureSession
        val reader = imageReader
        if (camera == null || session == null || reader == null) {
            appendLog("Kamera belum siap. Tekan Uji Sintetis untuk mencoba fitur tanpa kamera.")
            return
        }
        if (!busy.compareAndSet(false, true)) {
            appendLog("Masih memproses, tunggu sebentar...")
            return
        }
        try {
            val req = camera.createCaptureRequest(CameraDevice.TEMPLATE_STILL_CAPTURE)
            req.addTarget(reader.surface)
            applyControls(req, still = true)
            req.set(CaptureRequest.JPEG_ORIENTATION, jpegOrientation())
            session.capture(req.build(), captureCallback, bgHandler)
            appendLog("Menangkap foto ${captureSize.width}x${captureSize.height}...")
        } catch (e: Exception) {
            busy.set(false)
            appendLog("Gagal menangkap foto: ${e.message}")
        }
    }

    private val captureCallback = object : CameraCaptureSession.CaptureCallback() {
        override fun onCaptureCompleted(
            session: CameraCaptureSession,
            request: CaptureRequest,
            result: TotalCaptureResult,
        ) {
            appendLog("Sensor selesai, gambar diproses inti Rust...")
        }

        override fun onCaptureFailed(
            session: CameraCaptureSession,
            request: CaptureRequest,
            failure: CaptureFailure,
        ) {
            busy.set(false)
            appendLog("Capture gagal: alasan ${failure.reason}")
        }
    }

    private fun processCaptured(bytes: ByteArray) {
        try {
            val dir = outputDir ?: return
            val filter = filters[filterSpinner.selectedItemPosition.coerceIn(filters.indices)]
            val grid = if (overlayCheck.isChecked) {
                grids[gridSpinner.selectedItemPosition.coerceIn(grids.indices)]
            } else {
                "off"
            }
            val result = NativeBridge.nativeProcessCapture(
                bytes,
                dir.absolutePath,
                "jpeg",
                92,
                filter,
                grid,
                overlayCheck.isChecked,
                watermarkCheck.isChecked,
            )
            if (result.startsWith("OK|")) {
                val parts = result.split("|")
                val path = parts.getOrElse(1) { "" }
                val dim = parts.getOrElse(2) { "?" }
                val size = parts.getOrElse(3) { "?" }
                val credit = parts.getOrElse(4) { "?" }
                appendLog("Tersimpan: $path ($dim, $size byte, $credit)")
                publishToGallery(File(path))
            } else {
                appendLog("Gagal memproses foto: $result")
            }
        } catch (e: Exception) {
            appendLog("Gagal memproses foto: ${e.message}")
        } finally {
            busy.set(false)
        }
    }

    /** Salin hasil ke folder Pictures publik supaya muncul di Galeri Android. */
    private fun publishToGallery(file: File) {
        if (!file.exists()) return
        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                val values = ContentValues().apply {
                    put(MediaStore.Images.Media.DISPLAY_NAME, file.name)
                    put(MediaStore.Images.Media.MIME_TYPE, "image/jpeg")
                    put(MediaStore.Images.Media.RELATIVE_PATH, "Pictures/KameraPro")
                    put(MediaStore.Images.Media.IS_PENDING, 1)
                }
                val resolver = contentResolver
                val uri = resolver.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, values)
                if (uri != null) {
                    resolver.openOutputStream(uri)?.use { out -> file.inputStream().use { it.copyTo(out) } }
                    values.clear()
                    values.put(MediaStore.Images.Media.IS_PENDING, 0)
                    resolver.update(uri, values, null, null)
                    appendLog("Disalin ke Galeri Android: Pictures/KameraPro/${file.name}")
                }
            } else {
                MediaScannerConnection.scanFile(this, arrayOf(file.absolutePath), arrayOf("image/jpeg"), null)
            }
        } catch (e: Exception) {
            appendLog("Gagal menyalin ke galeri publik: ${e.message}")
        }
    }

    // ---------------------------------------------------------------------
    // Tombol fitur inti Rust
    // ---------------------------------------------------------------------

    private fun runSelftest() {
        if (!busy.compareAndSet(false, true)) return
        appendLog("Menjalankan uji sintetis (tanpa kamera)...")
        bgHandler.post {
            try {
                val dir = File(outputDir, "selftest").apply { mkdirs() }
                val report = NativeBridge.nativeSelftest(dir.absolutePath)
                appendLog(report)
            } catch (e: Exception) {
                appendLog("Selftest gagal: ${e.message}")
            } finally {
                busy.set(false)
            }
        }
    }

    private fun showGallery() {
        val dir = outputDir ?: return
        bgHandler.post {
            try {
                appendLog(NativeBridge.nativeGallery(dir.absolutePath))
            } catch (e: Exception) {
                appendLog("Galeri gagal dibaca: ${e.message}")
            }
        }
    }

    private fun showCredit() {
        bgHandler.post {
            try {
                appendLog(NativeBridge.nativeCredit())
            } catch (e: Exception) {
                appendLog("Kredit gagal dibaca: ${e.message}")
            }
        }
    }

    private fun showAbout() {
        bgHandler.post {
            try {
                val about = NativeBridge.nativeAbout()
                appendLog(about)
                mainHandler.post { Toast.makeText(this, "Kamera Pro (Apache-2.0, by Rann)", Toast.LENGTH_SHORT).show() }
            } catch (e: Exception) {
                appendLog("Tentang gagal dibaca: ${e.message}")
            }
        }
    }

    // ---------------------------------------------------------------------
    // UI kecil
    // ---------------------------------------------------------------------

    private fun updateManualLabels() {
        val iso = isoSteps[isoBar.progress.coerceIn(isoSteps.indices)]
        isoLabel.text = "ISO $iso"
        shutterLabel.text = formatShutter(shutterNs())
    }

    private fun shutterNs(): Long {
        val lo = exposureMinNs.coerceAtLeast(100_000L)
        val hi = exposureMaxNs.coerceAtLeast(lo)
        val f = shutterBar.progress.coerceIn(0, 100) / 100.0
        return (lo * (hi.toDouble() / lo.toDouble()).pow(f)).toLong()
    }

    private fun formatShutter(ns: Long): String {
        if (ns >= 1_000_000_000L) {
            return String.format("%.1f s", ns / 1_000_000_000.0)
        }
        val denom = (1_000_000_000.0 / ns.coerceAtLeast(1L)).toInt().coerceAtLeast(1)
        return "1/$denom s"
    }

    private fun seekListener(onChange: () -> Unit): SeekBar.OnSeekBarChangeListener {
        return object : SeekBar.OnSeekBarChangeListener {
            override fun onProgressChanged(seekBar: SeekBar?, progress: Int, fromUser: Boolean) {
                onChange()
                if (fromUser && manualCheck.isChecked) updatePreview()
            }

            override fun onStartTrackingTouch(seekBar: SeekBar?) {}
            override fun onStopTrackingTouch(seekBar: SeekBar?) {}
        }
    }

    private fun appendLog(text: String) {
        mainHandler.post {
            logText.append(text.trimEnd() + "\n")
            logScroll.post { logScroll.fullScroll(View.FOCUS_DOWN) }
        }
    }

    companion object {
        private const val REQ_CAMERA = 1001
    }
}
