package com.rannd.kamerapro

import android.app.Activity
import android.app.AlertDialog
import android.app.Dialog
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.MediaMetadataRetriever
import android.os.Bundle
import android.os.Environment
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.util.LruCache
import android.view.View
import android.view.ViewGroup
import android.widget.AbsListView
import android.widget.AdapterView
import android.widget.BaseAdapter
import android.widget.GridView
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import android.widget.Toast
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * Galeri hasil Kamera Pro: grid foto dan video, pratinjau, verifikasi kredit
 * (lewat inti Rust), dan hapus.
 */
class GalleryActivity : Activity() {
    private lateinit var grid: GridView
    private lateinit var emptyText: TextView
    private lateinit var dir: File
    private var files: List<File> = emptyList()
    private val cache = LruCache<String, Bitmap>(96)

    private val bgThread = HandlerThread("GaleriKameraPro").apply { start() }
    private val bgHandler = Handler(bgThread.looper)
    private val mainHandler = Handler(Looper.getMainLooper())

    private val density by lazy { resources.displayMetrics.density }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        dir = File(getExternalFilesDir(Environment.DIRECTORY_PICTURES), "KameraPro")

        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(0xFF000000.toInt())
            setPadding(dp(8), dp(12), dp(8), dp(8))
        }
        val title = TextView(this).apply {
            text = "Galeri Kamera Pro"
            setTextColor(0xFFFFFFFF.toInt())
            textSize = 20f
            setPadding(dp(4), dp(4), dp(4), dp(12))
        }
        emptyText = TextView(this).apply {
            text = "Belum ada foto atau video."
            setTextColor(0xFFAAAAAA.toInt())
            textSize = 14f
            setPadding(dp(4), dp(8), dp(4), dp(8))
            visibility = View.GONE
        }
        grid = GridView(this).apply {
            numColumns = 3
            horizontalSpacing = dp(4)
            verticalSpacing = dp(4)
            stretchMode = GridView.STRETCH_COLUMN_WIDTH
            adapter = galleryAdapter
            onItemClickListener = AdapterView.OnItemClickListener { _, _, position, _ ->
                files.getOrNull(position)?.let { showDialog(it) }
            }
        }
        root.addView(title)
        root.addView(emptyText)
        root.addView(grid, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        setContentView(root)
        refresh()
    }

    override fun onResume() {
        super.onResume()
        refresh()
    }

    override fun onDestroy() {
        bgThread.quitSafely()
        super.onDestroy()
    }

    private fun refresh() {
        files = dir.listFiles()
            ?.filter { it.isFile && isMedia(it) }
            ?.sortedByDescending { it.lastModified() }
            ?: emptyList()
        emptyText.visibility = if (files.isEmpty()) View.VISIBLE else View.GONE
        galleryAdapter.notifyDataSetChanged()
    }

    private fun isVideo(file: File): Boolean = file.extension.equals("mp4", ignoreCase = true)

    private fun isMedia(file: File): Boolean {
        val ext = file.extension.lowercase(Locale.US)
        return ext == "jpg" || ext == "jpeg" || ext == "png" || ext == "mp4"
    }

    private fun dp(value: Int): Int = (value * density).toInt()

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

    @Suppress("DEPRECATION")
    private fun videoFrame(file: File): Bitmap? {
        val retriever = MediaMetadataRetriever()
        return try {
            retriever.setDataSource(file.absolutePath)
            retriever.getFrameAtTime(0)
        } catch (e: Exception) {
            null
        } finally {
            try {
                retriever.release()
            } catch (e: Exception) {
                // abaikan
            }
        }
    }

    private fun loadThumb(file: File): Bitmap? {
        val key = file.absolutePath + ":" + file.lastModified()
        cache.get(key)?.let { return it }
        val bmp = if (isVideo(file)) videoFrame(file) else decodeSampled(file, 320)
        if (bmp != null) cache.put(key, bmp)
        return bmp
    }

    private val galleryAdapter = object : BaseAdapter() {
        override fun getCount(): Int = files.size
        override fun getItem(position: Int): Any = files[position]
        override fun getItemId(position: Int): Long = position.toLong()

        override fun getView(position: Int, convertView: View?, parent: ViewGroup?): View {
            val view = convertView as? ImageView ?: ImageView(this@GalleryActivity).apply {
                scaleType = ImageView.ScaleType.CENTER_CROP
                setBackgroundColor(0xFF1E1E1E.toInt())
                setPadding(1, 1, 1, 1)
            }
            val file = files[position]
            val size = if ((parent?.width ?: 0) > 0) (parent!!.width - dp(8)) / 3 else dp(110)
            view.layoutParams = AbsListView.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, size)
            view.tag = file.absolutePath + ":" + file.lastModified()
            val tag = view.tag
            view.setImageBitmap(null)
            bgHandler.post {
                val bmp = loadThumb(file)
                mainHandler.post {
                    if (view.tag == tag && bmp != null) view.setImageBitmap(bmp)
                }
            }
            return view
        }
    }

    private fun showDialog(file: File) {
        val dialog = Dialog(this, android.R.style.Theme_Black_NoTitleBar_Fullscreen)
        dialog.setContentView(R.layout.dialog_photo)
        val image = dialog.findViewById<ImageView>(R.id.dialogImage)
        val title = dialog.findViewById<TextView>(R.id.dialogTitle)
        val info = dialog.findViewById<TextView>(R.id.dialogInfo)
        val verify = dialog.findViewById<View>(R.id.dialogVerify)
        val delete = dialog.findViewById<View>(R.id.dialogDelete)
        val close = dialog.findViewById<View>(R.id.dialogClose)
        val closeButton = dialog.findViewById<View>(R.id.dialogCloseButton)

        title.text = file.name
        info.text = "Memuat..."
        val date = SimpleDateFormat("dd MMM yyyy HH:mm", Locale("id", "ID")).format(Date(file.lastModified()))
        val kind = if (isVideo(file)) "Video" else "Foto"
        info.text = "$kind | ${humanSize(file.length())} | $date"

        bgHandler.post {
            val bmp = if (isVideo(file)) videoFrame(file) else decodeSampled(file, 1600)
            mainHandler.post {
                if (bmp != null) {
                    image.setImageBitmap(bmp)
                } else {
                    info.text = "$kind | ${humanSize(file.length())} | $date | pratinjau tidak tersedia"
                }
            }
        }

        verify.setOnClickListener {
            bgHandler.post {
                val result = try {
                    NativeBridge.nativeVerifyFile(file.absolutePath)
                } catch (e: Exception) {
                    "Gagal verifikasi: ${e.message}"
                }
                mainHandler.post {
                    AlertDialog.Builder(this)
                        .setTitle("Verifikasi Kredit")
                        .setMessage(result)
                        .setPositiveButton("Tutup", null)
                        .show()
                }
            }
        }

        delete.setOnClickListener {
            AlertDialog.Builder(this)
                .setTitle("Hapus file?")
                .setMessage("${file.name} akan dihapus permanen.")
                .setPositiveButton("Hapus") { _, _ ->
                    val ok = file.delete()
                    Toast.makeText(this, if (ok) "File dihapus" else "Gagal menghapus file", Toast.LENGTH_SHORT).show()
                    dialog.dismiss()
                    refresh()
                }
                .setNegativeButton("Batal", null)
                .show()
        }

        close.setOnClickListener { dialog.dismiss() }
        closeButton.setOnClickListener { dialog.dismiss() }
        dialog.show()
    }

    private fun humanSize(bytes: Long): String {
        if (bytes < 1024) return "$bytes B"
        val kb = bytes / 1024.0
        if (kb < 1024) return String.format(Locale.US, "%.1f KB", kb)
        val mb = kb / 1024.0
        if (mb < 1024) return String.format(Locale.US, "%.1f MB", mb)
        return String.format(Locale.US, "%.2f GB", mb / 1024.0)
    }
}
