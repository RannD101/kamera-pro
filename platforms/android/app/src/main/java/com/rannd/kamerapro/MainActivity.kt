package com.rannd.kamerapro

import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.content.ContentValues
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Color
import android.graphics.ImageFormat
import android.graphics.Rect
import android.graphics.drawable.GradientDrawable
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraDevice
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CameraMetadata
import android.hardware.camera2.CaptureFailure
import android.hardware.camera2.CaptureRequest
import android.hardware.camera2.TotalCaptureResult
import android.media.ImageReader
import android.media.MediaRecorder
import android.media.MediaScannerConnection
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.provider.MediaStore
import android.util.Size
import android.view.GestureDetector
import android.view.MotionEvent
import android.view.OrientationEventListener
import android.view.ScaleGestureDetector
import android.view.Surface
import android.view.SurfaceHolder
import android.view.View
import android.view.WindowInsets
import android.widget.Button
import android.widget.CheckBox
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.SeekBar
import android.widget.TextView
import android.widget.Toast
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.math.abs
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.roundToInt

/**
 * Layar utama Kamera Pro Android.
 *
 * Kotlin memegang Camera2 (izin, preview, foto, video, kontrol hardware),
 * sedangkan inti Rust ([NativeBridge]) memproses hasil capture: rotasi,
 * potong rasio, filter, watermark, encode, dan metadata kredit wajib.
 */
class MainActivity : Activity(), SurfaceHolder.Callback {
    // Tampilan
    private lateinit var previewView: PreviewView
    private lateinit var viewfinder: ViewfinderView
    private lateinit var flashControl: View
    private lateinit var flashIcon: ImageView
    private lateinit var flashLabel: TextView
    private lateinit var aspectControl: View
    private lateinit var aspectLabel: TextView
    private lateinit var timerControl: View
    private lateinit var timerLabel: TextView
    private lateinit var gridControl: View
    private lateinit var gridLabel: TextView
    private lateinit var settingsButton: View
    private lateinit var statusChip: TextView
    private lateinit var recordingIndicator: TextView
    private lateinit var countdownText: TextView
    private lateinit var filterRow: LinearLayout
    private lateinit var proPanel: View
    private lateinit var evRow: View
    private lateinit var evLabel: TextView
    private lateinit var evBar: SeekBar
    private lateinit var isoRow: View
    private lateinit var isoLabel: TextView
    private lateinit var isoBar: SeekBar
    private lateinit var shutterRow: View
    private lateinit var shutterLabel: TextView
    private lateinit var shutterBar: SeekBar
    private lateinit var wbRow: View
    private lateinit var wbLabel: TextView
    private lateinit var wbButton: View
    private lateinit var zoomRow: View
    private lateinit var zoomLabel: TextView
    private lateinit var zoomBar: SeekBar
    private lateinit var modePhoto: TextView
    private lateinit var modeVideo: TextView
    private lateinit var thumbView: ImageView
    private lateinit var shutterButton: ShutterButton
    private lateinit var switchButton: View
    private lateinit var settingsSheet: View
    private lateinit var resolutionRow: TextView
    private lateinit var qualityRow: TextView
    private lateinit var proCheck: CheckBox
    private lateinit var manualCheck: CheckBox
    private lateinit var watermarkCheck: CheckBox
    private lateinit var selftestButton: Button
    private lateinit var creditButton: Button
    private lateinit var aboutButton: Button
    private lateinit var logScroll: View
    private lateinit var logText: TextView
    private lateinit var settingsClose: View
    private lateinit var settingsDoneButton: Button

    // Daftar pilihan
    private val filters = arrayOf("none", "mono", "sepia", "vivid", "cool", "warm", "negative")
    private val filterLabels = arrayOf("Normal", "Mono", "Sepia", "Vivid", "Cool", "Warm", "Negative")
    private val aspects = arrayOf("3:4", "9:16", "off")
    private val timers = intArrayOf(0, 3, 10)
    private val timerLabels = arrayOf("Off", "3 dtk", "10 dtk")
    private val grids = arrayOf("off", "thirds", "golden", "square")
    private val gridLabels = arrayOf("Off", "Sepertiga", "Golden", "Kotak")
    private val flashLabels = arrayOf("Off", "Auto", "Torch")
    private val isoSteps = intArrayOf(100, 200, 400, 800, 1600, 3200)
    private val qualitySteps = intArrayOf(100, 95, 92, 85, 75)
    private val wbNames = arrayOf("AUTO", "DAYLIGHT", "CLOUDY", "TUNGSTEN", "FLUORESCENT")
    private val wbModes = intArrayOf(
        CameraMetadata.CONTROL_AWB_MODE_AUTO,
        CameraMetadata.CONTROL_AWB_MODE_DAYLIGHT,
        CameraMetadata.CONTROL_AWB_MODE_CLOUDY_DAYLIGHT,
        CameraMetadata.CONTROL_AWB_MODE_INCANDESCENT,
        CameraMetadata.CONTROL_AWB_MODE_FLUORESCENT,
    )

    // Pilihan aktif
    private var filterIndex = 0
    private var aspectIndex = 0
    private var timerIndex = 0
    private var gridIndex = 0
    private var flashIndex = 0
    private var qualityIndex = 2
    private var proEnabled = false
    private var watermarkEnabled = true
    private var videoMode = false
    private var wbIndex = 0
    private var availableWb = mutableListOf<Int>()
    private var captureSizeIndex = 0

    // Kamera
    private var lensFacing = CameraCharacteristics.LENS_FACING_BACK
    private var cameraId: String? = null
    private var cameraDevice: CameraDevice? = null
    private var captureSession: CameraCaptureSession? = null
    private var imageReader: ImageReader? = null
    private var previewSurface: Surface? = null
    private var characteristics: CameraCharacteristics? = null
    private var captureSizeOptions: List<Size> = listOf(Size(1280, 720))
    private var captureSize: Size = Size(1280, 720)
    private var previewSize: Size = Size(1280, 720)
    private var videoSize: Size = Size(1280, 720)
    private var cameraCount = 0

    // Kemampuan perangkat
    private var manualSupported = false
    private var flashSupported = false
    private var evSupported = false
    private var evMin = 0
    private var evMax = 0
    private var evStep = 0.5f
    private var isoMin = 100
    private var isoMax = 3200
    private var exposureMinNs = 1_000_000L
    private var exposureMaxNs = 100_000_000L
    private var maxZoom = 1f

    // Status capture
    private val busy = AtomicBoolean(false)
    private var outputDir: File? = null
    private var countdownRunning = false
    @Volatile private var pendingRotation = 0
    @Volatile private var deviceOrientation = 0

    /** Mengikuti arah fisik HP walaupun layar UI dikunci potret. Dipakai hanya untuk hasil foto/video. */
    private lateinit var orientationListener: OrientationEventListener
    @Volatile private var pendingFilter = "none"
    @Volatile private var pendingAspect = "3:4"
    @Volatile private var pendingWatermark = true
    @Volatile private var pendingQuality = 92

    // Video
    private var mediaRecorder: MediaRecorder? = null
    private var recording = false
    private var recordStartedAt = 0L
    private var recordFile: File? = null

    private var statusRunnable: Runnable? = null

    private val bgThread = HandlerThread("KameraPro").apply { start() }
    private val bgHandler = Handler(bgThread.looper)
    private val mainHandler = Handler(Looper.getMainLooper())

    private val density by lazy { resources.displayMetrics.density }

    // ---------------------------------------------------------------------
    // Daur hidup
    // ---------------------------------------------------------------------

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_main)
        setupWindow()

        outputDir = File(getExternalFilesDir(Environment.DIRECTORY_PICTURES), "KameraPro").apply { mkdirs() }

        bindViews()
        restoreState(savedInstanceState)
        setupListeners()
        setupGestures()

        previewView.holder.addCallback(this)

        appendLog(NativeBridge.nativeVersion())
        appendLog("Kredit: " + (NativeBridge.nativeCredit().lines().firstOrNull() ?: ""))
        orientationListener = object : OrientationEventListener(this) {
            override fun onOrientationChanged(orientation: Int) {
                if (orientation == ORIENTATION_UNKNOWN) return
                deviceOrientation = ((orientation + 45) / 90 * 90) % 360
            }
        }
        updateAllLabels()
        updateModeUi()
        refreshThumbnail()

        flashControl.visibility = View.GONE
        flashSupported = false
        manualSupported = false
        manualCheck.isEnabled = false

        if (checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(arrayOf(Manifest.permission.CAMERA), REQ_CAMERA)
        }
    }

    private fun setupWindow() {
        window.statusBarColor = Color.TRANSPARENT
        window.navigationBarColor = Color.TRANSPARENT
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            window.setDecorFitsSystemWindows(false)
        } else {
            @Suppress("DEPRECATION")
            window.decorView.systemUiVisibility =
                View.SYSTEM_UI_FLAG_LAYOUT_STABLE or View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN or
                    View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
        }
        // Android 15 memaksa edge-to-edge untuk targetSdk 35, jadi konten diberi jarak insets
        // sendiri agar bar atas tidak tertimpa status bar dan tombol rana tidak terpotong nav bar.
        val root = findViewById<View>(R.id.root)
        root.setOnApplyWindowInsetsListener { v, insets ->
            val top: Int
            val bottom: Int
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                val bars = insets.getInsets(
                    WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout(),
                )
                top = bars.top
                bottom = bars.bottom
            } else {
                @Suppress("DEPRECATION")
                top = insets.systemWindowInsetTop
                @Suppress("DEPRECATION")
                bottom = insets.systemWindowInsetBottom
            }
            v.setPadding(0, top, 0, bottom)
            insets
        }
        root.requestApplyInsets()
    }

    private fun restoreState(b: Bundle?) {
        if (b == null) return
        aspectIndex = b.getInt("aspectIndex", 0).coerceIn(0, aspects.size - 1)
        flashIndex = b.getInt("flashIndex", 0).coerceIn(0, flashLabels.size - 1)
        timerIndex = b.getInt("timerIndex", 0).coerceIn(0, timers.size - 1)
        gridIndex = b.getInt("gridIndex", 0).coerceIn(0, grids.size - 1)
        filterIndex = b.getInt("filterIndex", 0).coerceIn(0, filters.size - 1)
        qualityIndex = b.getInt("qualityIndex", 2).coerceIn(0, qualitySteps.size - 1)
        lensFacing = b.getInt("lensFacing", CameraCharacteristics.LENS_FACING_BACK)
        videoMode = b.getBoolean("videoMode", false)
        proEnabled = b.getBoolean("proEnabled", false)
        watermarkEnabled = b.getBoolean("watermarkEnabled", true)
        proCheck.isChecked = proEnabled
        manualCheck.isChecked = b.getBoolean("manualMode", false)
        watermarkCheck.isChecked = watermarkEnabled
        proPanel.visibility = if (proEnabled) View.VISIBLE else View.GONE
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putInt("aspectIndex", aspectIndex)
        outState.putInt("flashIndex", flashIndex)
        outState.putInt("timerIndex", timerIndex)
        outState.putInt("gridIndex", gridIndex)
        outState.putInt("filterIndex", filterIndex)
        outState.putInt("qualityIndex", qualityIndex)
        outState.putInt("lensFacing", lensFacing)
        outState.putBoolean("videoMode", videoMode)
        outState.putBoolean("proEnabled", proEnabled)
        outState.putBoolean("watermarkEnabled", watermarkEnabled)
        outState.putBoolean("manualMode", manualCheck.isChecked)
    }

    override fun onResume() {
        super.onResume()
        refreshThumbnail()
        if (orientationListener.canDetectOrientation()) orientationListener.enable()
    }

    override fun onPause() {
        orientationListener.disable()
        if (recording) stopRecording()
        super.onPause()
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
        if (requestCode == REQ_AUDIO) {
            val granted = grantResults.isNotEmpty() && grantResults[0] == PackageManager.PERMISSION_GRANTED
            appendLog(
                if (granted) "Izin mikrofon diberikan: video akan menyertakan suara."
                else "Izin mikrofon ditolak: video direkam tanpa suara.",
            )
            return
        }
        if (requestCode != REQ_CAMERA) return
        if (grantResults.isNotEmpty() && grantResults[0] == PackageManager.PERMISSION_GRANTED) {
            appendLog("Izin kamera diberikan.")
            if (previewSurface?.isValid == true) openCamera()
        } else {
            appendLog("Izin kamera ditolak. Kamera tidak bisa dibuka, tapi Uji Sintetis dan Galeri tetap jalan.")
            showStatus("Izin kamera diperlukan", 3000)
        }
    }

    private fun bindViews() {
        previewView = findViewById(R.id.preview)
        viewfinder = findViewById(R.id.viewfinder)
        flashControl = findViewById(R.id.flashControl)
        flashIcon = findViewById(R.id.flashIcon)
        flashLabel = findViewById(R.id.flashLabel)
        aspectControl = findViewById(R.id.aspectControl)
        aspectLabel = findViewById(R.id.aspectLabel)
        timerControl = findViewById(R.id.timerControl)
        timerLabel = findViewById(R.id.timerLabel)
        gridControl = findViewById(R.id.gridControl)
        gridLabel = findViewById(R.id.gridLabel)
        settingsButton = findViewById(R.id.settingsButton)
        statusChip = findViewById(R.id.statusChip)
        recordingIndicator = findViewById(R.id.recordingIndicator)
        countdownText = findViewById(R.id.countdownText)
        filterRow = findViewById(R.id.filterRow)
        proPanel = findViewById(R.id.proPanel)
        evRow = findViewById(R.id.evRow)
        evLabel = findViewById(R.id.evLabel)
        evBar = findViewById(R.id.evBar)
        isoRow = findViewById(R.id.isoRow)
        isoLabel = findViewById(R.id.isoLabel)
        isoBar = findViewById(R.id.isoBar)
        shutterRow = findViewById(R.id.shutterRow)
        shutterLabel = findViewById(R.id.shutterLabel)
        shutterBar = findViewById(R.id.shutterBar)
        wbRow = findViewById(R.id.wbRow)
        wbLabel = findViewById(R.id.wbLabel)
        wbButton = findViewById(R.id.wbButton)
        zoomRow = findViewById(R.id.zoomRow)
        zoomLabel = findViewById(R.id.zoomLabel)
        zoomBar = findViewById(R.id.zoomBar)
        modePhoto = findViewById(R.id.modePhoto)
        modeVideo = findViewById(R.id.modeVideo)
        thumbView = findViewById(R.id.thumbView)
        shutterButton = findViewById(R.id.shutterButton)
        switchButton = findViewById(R.id.switchButton)
        settingsSheet = findViewById(R.id.settingsSheet)
        resolutionRow = findViewById(R.id.resolutionRow)
        qualityRow = findViewById(R.id.qualityRow)
        proCheck = findViewById(R.id.proCheck)
        manualCheck = findViewById(R.id.manualCheck)
        watermarkCheck = findViewById(R.id.watermarkCheck)
        selftestButton = findViewById(R.id.selftestButton)
        creditButton = findViewById(R.id.creditButton)
        aboutButton = findViewById(R.id.aboutButton)
        logScroll = findViewById(R.id.logScroll)
        logText = findViewById(R.id.logText)
        settingsClose = findViewById(R.id.settingsClose)
        settingsDoneButton = findViewById(R.id.settingsDoneButton)
    }

    private fun setupListeners() {
        flashControl.setOnClickListener {
            if (!flashSupported) return@setOnClickListener
            flashIndex = (flashIndex + 1) % flashLabels.size
            updateAllLabels()
            updatePreview()
        }
        aspectControl.setOnClickListener {
            if (recording) {
                showStatus("Sedang merekam video")
                return@setOnClickListener
            }
            aspectIndex = (aspectIndex + 1) % aspects.size
            showStatus("Rasio ${effectiveAspectLabel()}", 1200L)
            // Preview dibangun ulang agar rasionya persis sama dengan hasil foto (tidak ketarik).
            closeCamera()
            updateAllLabels()
            if (previewSurface?.isValid == true) openCamera()
        }
        timerControl.setOnClickListener {
            timerIndex = (timerIndex + 1) % timers.size
            updateAllLabels()
        }
        gridControl.setOnClickListener {
            gridIndex = (gridIndex + 1) % grids.size
            updateAllLabels()
        }
        settingsButton.setOnClickListener { openSettings() }
        settingsSheet.setOnClickListener { settingsSheet.visibility = View.GONE }
        settingsClose.setOnClickListener { settingsSheet.visibility = View.GONE }
        settingsDoneButton.setOnClickListener { settingsSheet.visibility = View.GONE }

        resolutionRow.setOnClickListener {
            if (captureSizeOptions.size <= 1) {
                showStatus("Hanya satu resolusi tersedia")
                return@setOnClickListener
            }
            captureSizeIndex = (captureSizeIndex + 1) % captureSizeOptions.size
            captureSize = captureSizeOptions[captureSizeIndex]
            updateSettingsRows()
            appendLog("Resolusi diganti ke ${captureSize.width}x${captureSize.height}")
            closeCamera()
            if (previewSurface?.isValid == true) openCamera()
        }
        qualityRow.setOnClickListener {
            qualityIndex = (qualityIndex + 1) % qualitySteps.size
            updateSettingsRows()
        }
        proCheck.setOnCheckedChangeListener { _, checked ->
            proEnabled = checked
            proPanel.visibility = if (proEnabled) View.VISIBLE else View.GONE
            updateFilterChips()
            updateProLabels()
            updatePreview()
        }
        manualCheck.setOnCheckedChangeListener { _, _ ->
            updateProLabels()
            updatePreview()
        }
        watermarkCheck.setOnCheckedChangeListener { _, checked -> watermarkEnabled = checked }

        evBar.setOnSeekBarChangeListener(seekListener { updateProLabels(); updatePreview() })
        isoBar.setOnSeekBarChangeListener(seekListener { updateProLabels(); updatePreview() })
        shutterBar.setOnSeekBarChangeListener(seekListener { updateProLabels(); updatePreview() })
        zoomBar.setOnSeekBarChangeListener(seekListener { updateProLabels(); updatePreview() })
        wbButton.setOnClickListener {
            if (availableWb.size <= 1) return@setOnClickListener
            wbIndex = (wbIndex + 1) % availableWb.size
            updateProLabels()
            updatePreview()
        }

        modePhoto.setOnClickListener {
            if (recording) {
                showStatus("Sedang merekam video")
                return@setOnClickListener
            }
            videoMode = false
            updateModeUi()
        }
        modeVideo.setOnClickListener {
            if (recording) {
                showStatus("Sedang merekam video")
                return@setOnClickListener
            }
            videoMode = true
            updateModeUi()
            ensureAudioPermission()
        }

        thumbView.setOnClickListener {
            startActivity(Intent(this, GalleryActivity::class.java))
        }
        shutterButton.setOnClickListener {
            if (videoMode) toggleRecording() else onShutterPressed()
        }
        switchButton.setOnClickListener { toggleLens() }

        selftestButton.setOnClickListener { runSelftest() }
        creditButton.setOnClickListener { showNativeTextDialog("Kredit Pembuat") { NativeBridge.nativeCredit() } }
        aboutButton.setOnClickListener { showNativeTextDialog("Tentang Kamera Pro") { NativeBridge.nativeAbout() } }
    }

    private fun setupGestures() {
        val tapDetector = GestureDetector(this, object : GestureDetector.SimpleOnGestureListener() {
            override fun onSingleTapUp(e: MotionEvent): Boolean {
                viewfinder.showFocus(e.x, e.y)
                triggerFocus()
                return true
            }
        })
        val scaleDetector = ScaleGestureDetector(this, object : ScaleGestureDetector.SimpleOnScaleGestureListener() {
            override fun onScale(detector: ScaleGestureDetector): Boolean {
                if (maxZoom <= 1.01f) return false
                val newZoom = (currentZoom() * detector.scaleFactor).coerceIn(1f, maxZoom)
                zoomBar.progress = (((newZoom - 1f) / (maxZoom - 1f)) * 100f).roundToInt().coerceIn(0, 100)
                updateProLabels()
                updatePreview()
                return true
            }
        })
        viewfinder.setOnTouchListener { _, event ->
            scaleDetector.onTouchEvent(event)
            if (!scaleDetector.isInProgress) tapDetector.onTouchEvent(event)
            true
        }
    }

    // ---------------------------------------------------------------------
    // Permukaan preview
    // ---------------------------------------------------------------------

    override fun surfaceCreated(holder: SurfaceHolder) {
        previewSurface = holder.surface
        openCamera()
    }

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        // Ukuran buffer SurfaceView sudah dikunci lewat setFixedSize di chooseSizes.
        appendLog("Buffer preview aktif: ${width}x${height}")
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        if (recording) stopRecording()
        previewSurface = null
        closeCamera()
    }

    // ---------------------------------------------------------------------
    // Camera2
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
        cameraCount = ids.size
        switchButton.visibility = if (cameraCount > 1) View.VISIBLE else View.INVISIBLE
        if (ids.isEmpty()) {
            appendLog("Kamera: tidak ada kamera fisik. Buka Pengaturan lalu pilih Uji Sintetis.")
            showStatus("Tidak ada kamera, coba Uji Sintetis", 4000)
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
        isoMin = isoRange?.lower ?: 100
        isoMax = isoRange?.upper ?: 3200
        exposureMinNs = expRange?.lower ?: 1_000_000L
        exposureMaxNs = expRange?.upper ?: 100_000_000L
        flashSupported = ch.get(CameraCharacteristics.FLASH_INFO_AVAILABLE) ?: false
        if (!flashSupported) flashIndex = 0

        val evRange = ch.get(CameraCharacteristics.CONTROL_AE_COMPENSATION_RANGE)
        val evStepR = ch.get(CameraCharacteristics.CONTROL_AE_COMPENSATION_STEP)
        evSupported = evRange != null && evRange.upper > evRange.lower && evStepR != null
        if (evSupported) {
            evMin = evRange!!.lower
            evMax = evRange.upper
            evStep = evStepR!!.toFloat()
            evBar.max = (evMax - evMin).coerceAtLeast(1)
            evBar.progress = (0 - evMin).coerceIn(0, evBar.max)
        }

        val wbAvail = ch.get(CameraCharacteristics.CONTROL_AWB_AVAILABLE_MODES)?.toSet() ?: emptySet()
        availableWb = mutableListOf()
        for (i in wbModes.indices) {
            if (wbAvail.isEmpty() || wbAvail.contains(wbModes[i])) availableWb.add(wbModes[i])
        }
        wbIndex = 0

        val maxZ = ch.get(CameraCharacteristics.SCALER_AVAILABLE_MAX_DIGITAL_ZOOM) ?: 1f
        maxZoom = maxZ.coerceIn(1f, 8f)
        val active = ch.get(CameraCharacteristics.SENSOR_INFO_ACTIVE_ARRAY_SIZE)
        if (active == null || active.width() <= 0 || active.height() <= 0) maxZoom = 1f

        // Kontrol yang tidak didukung hardware disembunyikan.
        flashControl.visibility = if (flashSupported) View.VISIBLE else View.GONE
        evRow.visibility = if (evSupported) View.VISIBLE else View.GONE
        isoRow.visibility = if (manualSupported) View.VISIBLE else View.GONE
        shutterRow.visibility = if (manualSupported) View.VISIBLE else View.GONE
        wbRow.visibility = if (availableWb.size > 1) View.VISIBLE else View.GONE
        zoomRow.visibility = if (maxZoom > 1.01f) View.VISIBLE else View.GONE
        manualCheck.isEnabled = manualSupported
        if (!manualSupported) manualCheck.isChecked = false

        val hwName = when (hw) {
            CameraCharacteristics.INFO_SUPPORTED_HARDWARE_LEVEL_LEGACY -> "LEGACY (dasar)"
            CameraCharacteristics.INFO_SUPPORTED_HARDWARE_LEVEL_LIMITED -> "LIMITED"
            CameraCharacteristics.INFO_SUPPORTED_HARDWARE_LEVEL_FULL -> "FULL"
            CameraCharacteristics.INFO_SUPPORTED_HARDWARE_LEVEL_3 -> "LEVEL_3"
            else -> "level $hw"
        }
        val facing = if (lensFacing == CameraCharacteristics.LENS_FACING_FRONT) "depan" else "belakang"
        appendLog(
            "Kamera $facing siap | hardware: $hwName | manual: ${if (manualSupported) "didukung" else "tidak didukung"} " +
                "| flash: ${if (flashSupported) "ada" else "tidak ada"} | zoom maks: ${String.format(Locale.US, "%.1fx", maxZoom)}",
        )
        updateAllLabels()
        updateProLabels()
    }

    /** Rasio aspek sensor penuh (biasanya 4:3). Dipakai untuk mode Full. */
    private fun sensorAspectRatio(ch: CameraCharacteristics): Float {
        val active = ch.get(CameraCharacteristics.SENSOR_INFO_ACTIVE_ARRAY_SIZE)
        if (active != null && active.width() > 0 && active.height() > 0) {
            return shortLongRatio(Size(active.width(), active.height()))
        }
        val map = ch.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP)
        val jpegSizes = map?.getOutputSizes(ImageFormat.JPEG) ?: emptyArray()
        val largest = jpegSizes.maxByOrNull { it.width.toLong() * it.height.toLong() }
        return if (largest != null) shortLongRatio(largest) else 3f / 4f
    }

    /**
     * Mengunci ukuran buffer preview ke ukuran stream kamera.
     *
     * Tanpa setFixedSize, SurfaceView memakai ukuran view sebagai ukuran buffer dan camera device
     * membulatkan stream ke ukuran terdekat, lalu SurfaceView meregangkan buffer itu ke seluruh
     * area view. Itulah yang membuat preview tampak gepeng saat rasio buffer berbeda dengan view.
     */
    private fun applyPreviewBufferSize() {
        try {
            previewView.holder.setFixedSize(previewSize.width, previewSize.height)
        } catch (e: Exception) {
            appendLog("Gagal mengunci ukuran buffer preview: ${e.message}")
        }
    }

    private fun chooseSizes(ch: CameraCharacteristics) {
        val map = ch.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP) ?: return
        val jpegSizes = map.getOutputSizes(ImageFormat.JPEG) ?: emptyArray()
        val sensorRatio = sensorAspectRatio(ch)

        // Batasi 8 MP supaya aman di perangkat kelas bawah (pemrosesan RGBA di Rust).
        val maxPixels = 8_000_000L
        val safeJpeg = jpegSizes
            .filter { it.width.toLong() * it.height.toLong() in 300_000L..maxPixels }
            .distinctBy { it.width.toString() + "x" + it.height }
            .sortedByDescending { it.width.toLong() * it.height.toLong() }
        // Pilih resolusi foto yang mengikuti aspek sensor penuh, supaya mode Full benar-benar
        // memperlihatkan seluruh bidang sensor, bukan potongan 16:9 dari ukuran terbesar <= 8 MP.
        val nativeAspect = safeJpeg.filter { abs(shortLongRatio(it) - sensorRatio) <= 0.01f }
        val options = (if (nativeAspect.isNotEmpty()) nativeAspect else safeJpeg).take(6)
        captureSizeOptions = if (options.isNotEmpty()) options else listOf(Size(1280, 960))
        if (captureSizeIndex >= captureSizeOptions.size) captureSizeIndex = 0
        captureSize = captureSizeOptions[captureSizeIndex]

        val previewSizes = map.getOutputSizes(SurfaceHolder::class.java) ?: emptyArray()
        val target = selectedAspectPortraitRatio()
        var pBest: Size? = null
        var pScore = Double.MAX_VALUE
        for (s in previewSizes) {
            if (s.width > 1920 || s.height > 1920) continue
            val longSide = maxOf(s.width, s.height).toDouble()
            val shortSide = minOf(s.width, s.height).toDouble()
            if (longSide <= 0.0) continue
            val portraitRatio = shortSide / longSide
            // Selisih rasio diberi bobot jauh lebih besar daripada ukuran, supaya preview selalu
            // memakai rasio yang benar walaupun ukuran target tidak tersedia persis.
            val ratioError = abs(portraitRatio - target.toDouble()) / target.coerceAtLeast(0.01f).toDouble()
            val score = ratioError * 100_000.0 + abs(longSide - 1440.0)
            if (score < pScore) {
                pScore = score
                pBest = s
            }
        }
        previewSize = pBest ?: Size(1280, 720)
        previewView.aspectRatio = previewDisplayRatio(previewSize)
        // Overlay (mask gelap, grid, bingkai sudut) wajib ikut rasio preview yang baru.
        // Kalau tidak, overlay masih memakai rasio sebelumnya sehingga garis bingkai terlihat
        // meleset dari tepi gambar preview.
        viewfinder.aspectRatio = previewDisplayRatio(previewSize)
        applyPreviewBufferSize()
        videoSize = chooseVideoSize(ch, map)
        updateSettingsRows()
        appendLog(
            "Capture ${captureSize.width}x${captureSize.height}, preview ${previewSize.width}x${previewSize.height} " +
                "(buffer dikunci), video ${videoSize.width}x${videoSize.height}",
        )
    }

    // ---------------------------------------------------------------------
    // Rasio dan orientasi
    // ---------------------------------------------------------------------

    private fun isLandscape(): Boolean {
        return deviceOrientation == 90 || deviceOrientation == 270
    }

    private fun shortLongRatio(size: Size): Float {
        val shortSide = minOf(size.width, size.height).toFloat()
        val longSide = maxOf(size.width, size.height).toFloat()
        return if (longSide <= 0f) 1f else shortSide / longSide
    }

    /** Rasio pendek:panjang yang dicari untuk ukuran preview kamera (short/long, selalu <= 1). */
    private fun selectedAspectPortraitRatio(): Float {
        val base = aspects[aspectIndex]
        if (base == "off") return shortLongRatio(captureSize)
        val parts = base.split(":")
        val w = parts.getOrNull(0)?.toFloatOrNull() ?: 3f
        val h = parts.getOrNull(1)?.toFloatOrNull() ?: 4f
        if (w <= 0f || h <= 0f) return shortLongRatio(captureSize)
        return minOf(w, h) / maxOf(w, h)
    }

    /** Rasio lebar:tinggi preview di layar. UI selalu potret, jadi selalu short/long. */
    private fun previewDisplayRatio(size: Size): Float {
        return shortLongRatio(size)
    }

    /** String rasio yang dikirim ke inti Rust sesuai orientasi layar saat foto diambil. */
    private fun effectiveAspect(): String {
        val base = aspects[aspectIndex]
        if (base == "off" || !isLandscape()) return base
        return when (base) {
            "3:4" -> "4:3"
            "9:16" -> "16:9"
            "4:3" -> "3:4"
            "16:9" -> "9:16"
            else -> base
        }
    }

    /** Label pilihan rasio di UI selalu mengikuti pilihan pengguna, UI tidak ikut miring. */
    private fun effectiveAspectLabel(): String {
        return when (aspects[aspectIndex]) {
            "off" -> "Full"
            "3:4" -> "3:4"
            "9:16" -> "9:16"
            else -> "Full"
        }
    }

    private fun chooseVideoSize(ch: CameraCharacteristics, map: android.hardware.camera2.params.StreamConfigurationMap): Size {
        val sizes = map.getOutputSizes(MediaRecorder::class.java) ?: emptyArray()
        val maxPixels = 1280L * 720L
        val target = if (aspects[aspectIndex] == "off") 16f / 9f else selectedAspectPortraitRatio()
        val candidates = sizes.filter {
            it.width.toLong() * it.height.toLong() <= maxPixels && minOf(it.width, it.height) >= 480
        }
        val pool = if (candidates.isNotEmpty()) candidates else sizes.toList()
        return pool.minByOrNull { s ->
            val longSide = maxOf(s.width, s.height).toDouble()
            val shortSide = minOf(s.width, s.height).toDouble()
            val ratio = if (longSide > 0.0) shortSide / longSide else 1.0
            abs(ratio - target) * 1000.0 + abs(longSide - 960.0)
        } ?: Size(1280, 720)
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
        closeSession()
        val reader = try {
            ImageReader.newInstance(captureSize.width, captureSize.height, ImageFormat.JPEG, 2)
        } catch (e: Exception) {
            appendLog("Gagal menyiapkan penangkap gambar: ${e.message}")
            return
        }
        reader.setOnImageAvailableListener({ r ->
            val image = try {
                r.acquireLatestImage()
            } catch (e: Exception) {
                null
            } ?: return@setOnImageAvailableListener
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
            camera.createCaptureSession(listOf(surf, reader.surface), sessionCallback, bgHandler)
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
        if (recording) return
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
        if (manualModeActive()) {
            val iso = isoSteps[isoBar.progress.coerceIn(isoSteps.indices)]
            builder.set(CaptureRequest.CONTROL_AE_MODE, CaptureRequest.CONTROL_AE_MODE_OFF)
            builder.set(CaptureRequest.SENSOR_SENSITIVITY, iso.coerceIn(isoMin, isoMax))
            builder.set(CaptureRequest.SENSOR_EXPOSURE_TIME, shutterNs().coerceIn(exposureMinNs, exposureMaxNs))
        } else {
            when {
                still && flashIndex == 1 && flashSupported -> {
                    builder.set(CaptureRequest.CONTROL_AE_MODE, CaptureRequest.CONTROL_AE_MODE_ON_AUTO_FLASH)
                    builder.set(CaptureRequest.FLASH_MODE, CaptureRequest.FLASH_MODE_SINGLE)
                }
                still && flashIndex == 2 && flashSupported -> {
                    builder.set(CaptureRequest.CONTROL_AE_MODE, CaptureRequest.CONTROL_AE_MODE_ON_ALWAYS_FLASH)
                    builder.set(CaptureRequest.FLASH_MODE, CaptureRequest.FLASH_MODE_SINGLE)
                }
                else -> {
                    builder.set(CaptureRequest.CONTROL_AE_MODE, CaptureRequest.CONTROL_AE_MODE_ON)
                    if (!still && flashSupported && flashIndex == 2) {
                        builder.set(CaptureRequest.FLASH_MODE, CaptureRequest.FLASH_MODE_TORCH)
                    }
                }
            }
            if (evSupported && proEnabled && !manualModeActive()) {
                builder.set(CaptureRequest.CONTROL_AE_EXPOSURE_COMPENSATION, currentEv())
            }
        }

        if (availableWb.isNotEmpty()) {
            builder.set(CaptureRequest.CONTROL_AWB_MODE, availableWb[wbIndex.coerceIn(availableWb.indices)])
        }
        val crop = cropRegion()
        if (crop != null) builder.set(CaptureRequest.SCALER_CROP_REGION, crop)
    }

    private fun manualModeActive(): Boolean = manualSupported && proEnabled && manualCheck.isChecked

    private fun currentEv(): Int = (evMin + evBar.progress).coerceIn(evMin, evMax)

    private fun currentZoom(): Float = 1f + (zoomBar.progress.coerceIn(0, 100) / 100f) * (maxZoom - 1f)

    private fun cropRegion(): Rect? {
        val ch = characteristics ?: return null
        val active = ch.get(CameraCharacteristics.SENSOR_INFO_ACTIVE_ARRAY_SIZE) ?: return null
        val zoom = currentZoom()
        if (zoom <= 1.001f) return active
        val w = (active.width() / zoom).roundToInt().coerceIn(1, active.width())
        val h = (active.height() / zoom).roundToInt().coerceIn(1, active.height())
        val cx = active.centerX()
        val cy = active.centerY()
        val left = (cx - w / 2).coerceIn(active.left, active.right - w)
        val top = (cy - h / 2).coerceIn(active.top, active.bottom - h)
        return Rect(left, top, left + w, top + h)
    }

    private fun triggerFocus() {
        val camera = cameraDevice ?: return
        val session = captureSession ?: return
        val ch = characteristics ?: return
        val afModes = ch.get(CameraCharacteristics.CONTROL_AF_AVAILABLE_MODES) ?: return
        if (!afModes.contains(CaptureRequest.CONTROL_AF_MODE_AUTO)) return
        try {
            val req = camera.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW)
            previewSurface?.let { req.addTarget(it) }
            req.set(CaptureRequest.CONTROL_AF_MODE, CaptureRequest.CONTROL_AF_MODE_AUTO)
            req.set(CaptureRequest.CONTROL_AF_TRIGGER, CaptureRequest.CONTROL_AF_TRIGGER_START)
            applyControls(req, still = false)
            session.capture(req.build(), null, bgHandler)
        } catch (e: Exception) {
            // fokus otomatis tidak wajib berhasil
        }
    }

    @Suppress("DEPRECATION")
    private fun jpegOrientation(): Int {
        val ch = characteristics ?: return 0
        val sensor = ch.get(CameraCharacteristics.SENSOR_ORIENTATION) ?: 0
        // deviceOrientation mengikuti arah fisik HP (0 potret, 90/270 lanskap, 180 terbalik).
        val degrees = deviceOrientation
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

    private fun closeSession() {
        try {
            captureSession?.close()
        } catch (e: Exception) {
            // abaikan
        }
        captureSession = null
    }

    private fun closeCamera() {
        closeSession()
        try {
            cameraDevice?.close()
        } catch (e: Exception) {
            // abaikan
        }
        cameraDevice = null
        closeReader()
    }

    private fun toggleLens() {
        if (recording) {
            showStatus("Sedang merekam video")
            return
        }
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
            showStatus("Lensa ${if (target == CameraCharacteristics.LENS_FACING_FRONT) "depan" else "belakang"} tidak tersedia", 2500)
            return
        }
        lensFacing = target
        closeCamera()
        if (previewSurface?.isValid == true) openCamera()
    }

    // ---------------------------------------------------------------------
    // Ambil foto
    // ---------------------------------------------------------------------

    private fun onShutterPressed() {
        if (countdownRunning) return
        val delay = timers[timerIndex]
        if (delay <= 0) {
            takePhoto()
            return
        }
        countdownRunning = true
        var remaining = delay
        countdownText.visibility = View.VISIBLE
        fun tick() {
            if (remaining <= 0) {
                countdownText.visibility = View.GONE
                countdownRunning = false
                takePhoto()
                return
            }
            countdownText.text = remaining.toString()
            remaining -= 1
            mainHandler.postDelayed({ tick() }, 1000)
        }
        tick()
    }

    private fun takePhoto() {
        val camera = cameraDevice
        val session = captureSession
        val reader = imageReader
        if (camera == null || session == null || reader == null) {
            showStatus("Kamera belum siap", 2000)
            appendLog("Kamera belum siap. Buka Pengaturan lalu pilih Uji Sintetis untuk mencoba tanpa kamera.")
            return
        }
        if (!busy.compareAndSet(false, true)) {
            showStatus("Masih memproses, tunggu sebentar", 1500)
            return
        }
        pendingRotation = jpegOrientation()
        pendingFilter = filters[filterIndex]
        pendingAspect = effectiveAspect()
        pendingWatermark = watermarkEnabled
        pendingQuality = qualitySteps[qualityIndex]
        shutterButton.isBusy = true
        try {
            val req = camera.createCaptureRequest(CameraDevice.TEMPLATE_STILL_CAPTURE)
            req.addTarget(reader.surface)
            applyControls(req, still = true)
            // JPEG dibiarkan dalam orientasi sensor; inti Rust memutar sesuai pendingRotation.
            req.set(CaptureRequest.JPEG_ORIENTATION, 0)
            session.capture(req.build(), captureCallback, bgHandler)
        } catch (e: Exception) {
            busy.set(false)
            shutterButton.isBusy = false
            appendLog("Gagal menangkap foto: ${e.message}")
            showStatus("Gagal menangkap foto", 2000)
        }
    }

    private val captureCallback = object : CameraCaptureSession.CaptureCallback() {
        override fun onCaptureCompleted(
            session: CameraCaptureSession,
            request: CaptureRequest,
            result: TotalCaptureResult,
        ) {
            // proses berlanjut saat ImageReader menerima JPEG
        }

        override fun onCaptureFailed(
            session: CameraCaptureSession,
            request: CaptureRequest,
            failure: CaptureFailure,
        ) {
            busy.set(false)
            mainHandler.post {
                shutterButton.isBusy = false
                appendLog("Capture gagal: alasan ${failure.reason}")
                showStatus("Capture gagal", 2000)
            }
        }
    }

    private fun processCaptured(bytes: ByteArray) {
        var status = "Gagal memproses foto"
        var savedPath = ""
        var savedDim = ""
        try {
            val dir = outputDir ?: return
            val result = NativeBridge.nativeProcessCapture(
                bytes,
                dir.absolutePath,
                "jpeg",
                pendingQuality,
                pendingFilter,
                "off",
                false,
                pendingWatermark,
                pendingAspect,
                pendingRotation,
            )
            if (result.startsWith("OK|")) {
                val parts = result.split("|")
                savedPath = parts.getOrElse(1) { "" }
                savedDim = parts.getOrElse(2) { "?" }
                val size = parts.getOrElse(3) { "?" }
                val credit = parts.getOrElse(4) { "?" }
                appendLog("Tersimpan: $savedPath ($savedDim, $size byte, $credit)")
                publishToGallery(File(savedPath), isVideo = false)
                status = "Tersimpan $savedDim"
            } else {
                status = "Gagal memproses foto"
                appendLog("Gagal memproses foto: $result")
            }
        } catch (e: Exception) {
            status = "Gagal memproses foto"
            appendLog("Gagal memproses foto: ${e.message}")
        } finally {
            busy.set(false)
            mainHandler.post {
                shutterButton.isBusy = false
                showStatus(status, 1800)
                if (savedPath.isNotEmpty()) refreshThumbnail()
            }
            if (savedPath.isNotEmpty()) {
                appendLog("Hasil $savedDim tersimpan di galeri aplikasi.")
            }
        }
    }

    /** Salin hasil ke folder publik supaya muncul di Galeri Android. */
    private fun publishToGallery(file: File, isVideo: Boolean) {
        if (!file.exists()) return
        val mime = when {
            isVideo -> "video/mp4"
            file.extension.equals("png", ignoreCase = true) -> "image/png"
            else -> "image/jpeg"
        }
        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                val collection = if (isVideo) {
                    MediaStore.Video.Media.EXTERNAL_CONTENT_URI
                } else {
                    MediaStore.Images.Media.EXTERNAL_CONTENT_URI
                }
                val relative = if (isVideo) "Movies/KameraPro" else "Pictures/KameraPro"
                val values = ContentValues().apply {
                    put(MediaStore.MediaColumns.DISPLAY_NAME, file.name)
                    put(MediaStore.MediaColumns.MIME_TYPE, mime)
                    put(MediaStore.MediaColumns.RELATIVE_PATH, relative)
                    put(MediaStore.MediaColumns.IS_PENDING, 1)
                }
                val resolver = contentResolver
                val uri = resolver.insert(collection, values)
                if (uri != null) {
                    resolver.openOutputStream(uri)?.use { out -> file.inputStream().use { it.copyTo(out) } }
                    val done = ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }
                    resolver.update(uri, done, null, null)
                    appendLog("Disalin ke Galeri Android: $relative/${file.name}")
                }
            } else {
                MediaScannerConnection.scanFile(this, arrayOf(file.absolutePath), arrayOf(mime), null)
            }
        } catch (e: Exception) {
            appendLog("Gagal menyalin ke galeri publik: ${e.message}")
        }
    }

    // ---------------------------------------------------------------------
    // Rekam video
    // ---------------------------------------------------------------------

    private fun toggleRecording() {
        if (recording) stopRecording() else startRecording()
    }

    @Suppress("DEPRECATION")
    private fun createMediaRecorder(): MediaRecorder {
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            MediaRecorder(this)
        } else {
            MediaRecorder()
        }
    }

    private fun ensureAudioPermission() {
        if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(arrayOf(Manifest.permission.RECORD_AUDIO), REQ_AUDIO)
        }
    }

    private fun startRecording() {
        if (busy.get()) {
            showStatus("Masih memproses...", 1500)
            return
        }
        val camera = cameraDevice
        val surf = previewSurface
        val ch = characteristics
        val dir = outputDir
        if (camera == null || surf == null || !surf.isValid || ch == null || dir == null) {
            showStatus("Kamera belum siap", 2000)
            return
        }
        try {
            captureSession?.stopRepeating()
            val size = videoSize
            val file = File(dir, "video_" + timestampName() + ".mp4")
            recordFile = file
            val recorder = createMediaRecorder()
            mediaRecorder = recorder
            val hasAudio = checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED
            if (hasAudio) {
                recorder.setAudioSource(MediaRecorder.AudioSource.MIC)
            }
            recorder.setVideoSource(MediaRecorder.VideoSource.SURFACE)
            recorder.setOutputFormat(MediaRecorder.OutputFormat.MPEG_4)
            recorder.setOutputFile(file.absolutePath)
            recorder.setVideoEncodingBitRate(6_000_000)
            recorder.setVideoFrameRate(30)
            recorder.setVideoSize(size.width, size.height)
            recorder.setVideoEncoder(MediaRecorder.VideoEncoder.H264)
            if (hasAudio) {
                recorder.setAudioEncoder(MediaRecorder.AudioEncoder.AAC)
                recorder.setAudioEncodingBitRate(128_000)
                recorder.setAudioSamplingRate(44_100)
            }
            recorder.setOrientationHint(jpegOrientation())
            recorder.prepare()
            closeReader()
            camera.createCaptureSession(listOf(surf, recorder.surface), recordingSessionCallback, mainHandler)
        } catch (e: Exception) {
            appendLog("Gagal mulai merekam: ${e.message}")
            showStatus("Gagal mulai merekam", 2500)
            cleanupRecorder()
            recordFile = null
            recreatePreview()
        }
    }

    private val recordingSessionCallback = object : CameraCaptureSession.StateCallback() {
        override fun onConfigured(session: CameraCaptureSession) {
            val camera = cameraDevice
            val recorder = mediaRecorder
            if (camera == null || recorder == null) return
            captureSession = session
            try {
                val req = camera.createCaptureRequest(CameraDevice.TEMPLATE_RECORD)
                previewSurface?.let { req.addTarget(it) }
                req.addTarget(recorder.surface)
                applyControls(req, still = false)
                session.setRepeatingRequest(req.build(), null, mainHandler)
                recorder.start()
                recording = true
                recordStartedAt = System.currentTimeMillis()
                shutterButton.isRecording = true
                recordingIndicator.text = "● REC 00:00"
                recordingIndicator.visibility = View.VISIBLE
                mainHandler.post(recordTimer)
                appendLog("Merekam video ${videoSize.width}x${videoSize.height}...")
            } catch (e: Exception) {
                appendLog("Gagal merekam: ${e.message}")
                showStatus("Gagal merekam", 2500)
                cleanupRecorder()
                recordFile = null
                recreatePreview()
            }
        }

        override fun onConfigureFailed(session: CameraCaptureSession) {
            appendLog("Sesi rekaman gagal dibuat.")
            showStatus("Gagal merekam", 2500)
            cleanupRecorder()
            recordFile = null
            recreatePreview()
        }
    }

    private val recordTimer = object : Runnable {
        override fun run() {
            if (!recording) return
            val elapsed = ((System.currentTimeMillis() - recordStartedAt) / 1000).toInt()
            recordingIndicator.text = String.format(Locale.US, "● REC %02d:%02d", elapsed / 60, elapsed % 60)
            mainHandler.postDelayed(this, 500)
        }
    }

    private fun stopRecording() {
        if (!recording) return
        recording = false
        mainHandler.removeCallbacks(recordTimer)
        shutterButton.isRecording = false
        recordingIndicator.visibility = View.GONE
        val file = recordFile
        recordFile = null
        try {
            captureSession?.stopRepeating()
        } catch (e: Exception) {
            // abaikan
        }
        val recorder = mediaRecorder
        mediaRecorder = null
        var ok = false
        try {
            recorder?.stop()
            ok = true
        } catch (e: Exception) {
            appendLog("Rekaman gagal: ${e.message}")
        }
        try {
            recorder?.reset()
        } catch (e: Exception) {
            // abaikan
        }
        try {
            recorder?.release()
        } catch (e: Exception) {
            // abaikan
        }
        if (ok && file != null && file.exists()) {
            appendLog("Video selesai: ${file.name} (${file.length()} byte)")
            showStatus("Video tersimpan", 1800)
            val f = file
            bgHandler.post {
                val stamp = try {
                    NativeBridge.nativeStampVideo(f.absolutePath)
                } catch (e: Exception) {
                    "ERR|${e.message}"
                }
                appendLog("Metadata kredit video: $stamp")
                publishToGallery(f, isVideo = true)
                mainHandler.post { refreshThumbnail() }
            }
        } else if (file != null && file.exists()) {
            try {
                file.delete()
            } catch (e: Exception) {
                // abaikan
            }
        }
        recreatePreview()
    }

    private fun cleanupRecorder() {
        val r = mediaRecorder
        mediaRecorder = null
        recording = false
        mainHandler.removeCallbacks(recordTimer)
        shutterButton.isRecording = false
        recordingIndicator.visibility = View.GONE
        try {
            r?.reset()
        } catch (e: Exception) {
            // abaikan
        }
        try {
            r?.release()
        } catch (e: Exception) {
            // abaikan
        }
    }

    private fun recreatePreview() {
        val camera = cameraDevice ?: return
        if (previewSurface?.isValid == true) createPreviewSession(camera)
    }

    // ---------------------------------------------------------------------
    // Label dan status UI
    // ---------------------------------------------------------------------

    private fun updateAllLabels() {
        flashLabel.text = flashLabels[flashIndex].uppercase(Locale.US)
        flashIcon.setColorFilter(if (flashIndex == 0) Color.WHITE else Color.parseColor("#FFD60A"))
        aspectLabel.text = effectiveAspectLabel()
        val viewRatio = if (characteristics == null || cameraDevice == null) {
            selectedAspectPortraitRatio()
        } else {
            previewDisplayRatio(previewSize)
        }
        viewfinder.aspectRatio = viewRatio
        timerLabel.text = timerLabels[timerIndex].uppercase(Locale.US)
        timerLabel.setTextColor(if (timers[timerIndex] == 0) Color.parseColor("#FFEAEAEA") else Color.parseColor("#FFD60A"))
        gridLabel.text = gridLabels[gridIndex].uppercase(Locale.US)
        gridLabel.setTextColor(if (gridIndex == 0) Color.parseColor("#FFEAEAEA") else Color.parseColor("#FFD60A"))
        viewfinder.gridKind = grids[gridIndex]
        updateFilterChips()
        updateProLabels()
        updateSettingsRows()
        updateModeUi()
    }

    private fun updateFilterChips() {
        filterRow.removeAllViews()
        for (i in filters.indices) {
            val chip = makeChip(filterLabels[i], i == filterIndex)
            chip.setOnClickListener {
                filterIndex = i
                updateFilterChips()
                updatePreview()
            }
            filterRow.addView(chip)
        }
        val proChip = makeChip("PRO", proEnabled)
        proChip.setOnClickListener {
            proCheck.isChecked = !proCheck.isChecked
        }
        filterRow.addView(proChip)
    }

    private fun makeChip(text: String, selected: Boolean): TextView {
        val tv = TextView(this)
        tv.text = text
        tv.textSize = 12f
        tv.setPadding(dp(14), dp(6), dp(14), dp(6))
        tv.setTextColor(if (selected) Color.BLACK else Color.WHITE)
        tv.background = GradientDrawable().apply {
            cornerRadius = dp(16).toFloat()
            setColor(if (selected) Color.WHITE else 0x66000000)
            setStroke(dp(1), if (selected) Color.WHITE else 0x55FFFFFF)
        }
        val lp = LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT)
        lp.marginEnd = dp(6)
        tv.layoutParams = lp
        return tv
    }

    private fun updateModeUi() {
        val photoActive = !videoMode
        styleMode(modePhoto, photoActive)
        styleMode(modeVideo, !photoActive)
        if (videoMode) {
            shutterButton.isRecording = recording
        } else {
            shutterButton.isRecording = false
        }
    }

    private fun styleMode(view: TextView, active: Boolean) {
        view.setTextColor(if (active) Color.BLACK else Color.parseColor("#FFBBBBBB"))
        view.background = GradientDrawable().apply {
            cornerRadius = dp(10).toFloat()
            setColor(if (active) Color.WHITE else 0x26FFFFFF)
        }
    }

    private fun updateProLabels() {
        val iso = isoSteps[isoBar.progress.coerceIn(isoSteps.indices)]
        isoLabel.text = "ISO $iso"
        shutterLabel.text = formatShutter(shutterNs())
        val evVal = currentEv() * evStep
        evLabel.text = String.format(Locale.US, "EV %+.1f", evVal)
        zoomLabel.text = String.format(Locale.US, "Zoom %.1fx", currentZoom())
        wbLabel.text = "WB: ${wbNames.getOrElse(wbIndex) { "AUTO" }}"
        val manual = manualModeActive()
        isoBar.isEnabled = manual
        shutterBar.isEnabled = manual
        evBar.isEnabled = !manual && evSupported
    }

    private fun updateSettingsRows() {
        val size = captureSize
        val mp = size.width.toLong() * size.height.toLong() / 1_000_000.0
        resolutionRow.text = String.format(
            Locale.US,
            "Resolusi foto: %dx%d (%.0f MP)%s",
            size.width, size.height, mp,
            if (captureSizeOptions.size > 1) " [ketuk ganti]" else "",
        )
        qualityRow.text = "Kualitas JPEG: ${qualitySteps[qualityIndex]} [ketuk ganti]"
        watermarkCheck.isChecked = watermarkEnabled
        proCheck.isChecked = proEnabled
    }

    private fun openSettings() {
        updateSettingsRows()
        settingsSheet.visibility = View.VISIBLE
    }

    private fun shutterNs(): Long {
        val lo = exposureMinNs.coerceAtLeast(100_000L)
        val hi = exposureMaxNs.coerceAtLeast(lo)
        val f = shutterBar.progress.coerceIn(0, 100) / 100.0
        return (lo * (hi.toDouble() / lo.toDouble()).pow(f)).toLong()
    }

    private fun formatShutter(ns: Long): String {
        if (ns >= 1_000_000_000L) {
            return String.format(Locale.US, "%.1f s", ns / 1_000_000_000.0)
        }
        val denom = (1_000_000_000.0 / ns.coerceAtLeast(1L)).toInt().coerceAtLeast(1)
        return "1/$denom s"
    }

    private fun seekListener(onChange: () -> Unit): SeekBar.OnSeekBarChangeListener {
        return object : SeekBar.OnSeekBarChangeListener {
            override fun onProgressChanged(seekBar: SeekBar?, progress: Int, fromUser: Boolean) {
                if (fromUser) onChange()
            }

            override fun onStartTrackingTouch(seekBar: SeekBar?) {}
            override fun onStopTrackingTouch(seekBar: SeekBar?) {}
        }
    }

    private fun showStatus(text: String, durationMs: Long = 2000) {
        mainHandler.post {
            statusChip.text = text
            statusChip.visibility = View.VISIBLE
            statusRunnable?.let { mainHandler.removeCallbacks(it) }
            val r = Runnable { statusChip.visibility = View.GONE }
            statusRunnable = r
            mainHandler.postDelayed(r, durationMs)
        }
    }

    private fun appendLog(text: String) {
        mainHandler.post {
            logText.append(text.trimEnd() + "\n")
            logScroll.post { logScroll.scrollTo(0, logText.height) }
        }
    }

    private fun dp(value: Int): Int = (value * density).toInt()

    private fun timestampName(): String = SimpleDateFormat("yyyyMMdd_HHmmss", Locale.US).format(Date())

    // ---------------------------------------------------------------------
    // Thumbnail galeri
    // ---------------------------------------------------------------------

    private fun refreshThumbnail() {
        val dir = outputDir ?: return
        bgHandler.post {
            val newest = dir.listFiles()?.filter { f ->
                f.isFile && (f.extension.equals("jpg", true) || f.extension.equals("jpeg", true) ||
                    f.extension.equals("png", true))
            }?.maxByOrNull { it.lastModified() }
            val bmp = newest?.let { decodeSampled(it, 160) }
            mainHandler.post {
                if (bmp != null) thumbView.setImageBitmap(bmp) else thumbView.setImageBitmap(null)
            }
        }
    }

    private fun decodeSampled(file: File, reqSize: Int): Bitmap? {
        return try {
            val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeFile(file.absolutePath, bounds)
            if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
            var sample = 1
            while (bounds.outWidth / (sample * 2) >= reqSize || bounds.outHeight / (sample * 2) >= reqSize) {
                sample *= 2
            }
            val opts = BitmapFactory.Options().apply { inSampleSize = sample }
            BitmapFactory.decodeFile(file.absolutePath, opts)
        } catch (e: Exception) {
            null
        }
    }

    // ---------------------------------------------------------------------
    // Fitur inti Rust
    // ---------------------------------------------------------------------

    private fun runSelftest() {
        if (!busy.compareAndSet(false, true)) return
        appendLog("Menjalankan uji sintetis (tanpa kamera)...")
        showStatus("Menjalankan uji sintetis...", 3000)
        bgHandler.post {
            val report = try {
                val dir = File(outputDir, "selftest").apply { mkdirs() }
                NativeBridge.nativeSelftest(dir.absolutePath)
            } catch (e: Exception) {
                "Selftest gagal: ${e.message}"
            }
            busy.set(false)
            appendLog(report)
            mainHandler.post {
                AlertDialog.Builder(this)
                    .setTitle("Uji Sintetis")
                    .setMessage(report)
                    .setPositiveButton("Tutup", null)
                    .show()
            }
        }
    }

    private fun showNativeTextDialog(title: String, loader: () -> String) {
        bgHandler.post {
            val text = try {
                loader()
            } catch (e: Exception) {
                "Gagal membaca: ${e.message}"
            }
            appendLog(text)
            mainHandler.post {
                AlertDialog.Builder(this)
                    .setTitle(title)
                    .setMessage(text)
                    .setPositiveButton("Tutup", null)
                    .show()
            }
        }
    }

    companion object {
        private const val REQ_CAMERA = 1001
        private const val REQ_AUDIO = 1002
    }
}
