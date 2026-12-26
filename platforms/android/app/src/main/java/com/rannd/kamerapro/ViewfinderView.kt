package com.rannd.kamerapro

import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RectF
import android.util.AttributeSet
import android.view.View

/**
 * Lapisan di atas preview kamera:
 * 1. Area di luar rasio aspek yang dipilih digelapkan (mask), sehingga
 *    pengguna melihat persis bagian yang akan tersimpan.
 * 2. Garis bantu (grid sepertiga, golden ratio, atau kotak).
 * 3. Bingkai sudut area foto.
 * 4. Animasi cincin fokus saat pengguna mengetuk layar.
 */
class ViewfinderView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
) : View(context, attrs) {
    /** Rasio lebar:tinggi area foto dalam orientasi layar (mis. 3:4 = 0.75). 0 = penuh. */
    var aspectRatio: Float = 3f / 4f
        set(value) {
            field = value
            invalidate()
        }

    /** "off", "thirds", "golden", atau "square". */
    var gridKind: String = "off"
        set(value) {
            field = value
            invalidate()
        }

    private var focusX = 0f
    private var focusY = 0f
    private var focusAlpha = 0f

    private val density = resources.displayMetrics.density
    private val dimPaint = Paint().apply { color = 0xB8000000.toInt() }
    private val gridPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = 0x66FFFFFF
        style = Paint.Style.STROKE
        strokeWidth = 1f * density
    }
    private val cornerPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = 0xCCFFFFFF.toInt()
        style = Paint.Style.STROKE
        strokeWidth = 2f * density
        strokeCap = Paint.Cap.ROUND
    }

    private val focusPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = 0xFFFFD60A.toInt()
        style = Paint.Style.STROKE
        strokeWidth = 3f * density
    }

    /** Kotak area foto pada koordinat view. */
    fun cropRect(): RectF {
        val w = width.toFloat()
        val h = height.toFloat()
        if (w <= 0f || h <= 0f) return RectF(0f, 0f, w, h)
        if (aspectRatio <= 0f) return RectF(0f, 0f, w, h)
        var cw = w
        var ch = cw / aspectRatio
        if (ch > h) {
            ch = h
            cw = ch * aspectRatio
        }
        val left = (w - cw) / 2f
        val top = (h - ch) / 2f
        return RectF(left, top, left + cw, top + ch)
    }

    /** Tampilkan animasi cincin fokus di posisi sentuh. */
    fun showFocus(x: Float, y: Float) {
        focusX = x
        focusY = y
        focusAlpha = 1f
        invalidate()
        val anim = android.animation.ValueAnimator.ofFloat(1f, 0f)
        anim.duration = 900
        anim.addUpdateListener { a ->
            focusAlpha = a.animatedValue as Float
            invalidate()
        }
        anim.start()
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val w = width.toFloat()
        val h = height.toFloat()
        val r = cropRect()

        // Mask area di luar crop.
        if (r.left > 0f) canvas.drawRect(0f, 0f, r.left, h, dimPaint)
        if (r.right < w) canvas.drawRect(r.right, 0f, w, h, dimPaint)
        if (r.top > 0f) canvas.drawRect(r.left, 0f, r.right, r.top, dimPaint)
        if (r.bottom < h) canvas.drawRect(r.left, r.bottom, r.right, h, dimPaint)

        // Grid di dalam area foto.
        when (gridKind) {
            "thirds" -> {
                for (i in 1..2) {
                    val x = r.left + r.width() * i / 3f
                    val y = r.top + r.height() * i / 3f
                    canvas.drawLine(x, r.top, x, r.bottom, gridPaint)
                    canvas.drawLine(r.left, y, r.right, y, gridPaint)
                }
            }
            "golden" -> {
                val fx = r.left + r.width() * 0.382f
                val fx2 = r.left + r.width() * 0.618f
                val fy = r.top + r.height() * 0.382f
                val fy2 = r.top + r.height() * 0.618f
                canvas.drawLine(fx, r.top, fx, r.bottom, gridPaint)
                canvas.drawLine(fx2, r.top, fx2, r.bottom, gridPaint)
                canvas.drawLine(r.left, fy, r.right, fy, gridPaint)
                canvas.drawLine(r.left, fy2, r.right, fy2, gridPaint)
            }
            "square" -> {
                val side = minOf(r.width(), r.height())
                val left = r.left + (r.width() - side) / 2f
                val top = r.top + (r.height() - side) / 2f
                canvas.drawRect(left, top, left + side, top + side, gridPaint)
            }
        }

        // Bingkai sudut menempel di tepi area foto, jadi garis putih sudut dan batas mask
        // adalah garis yang sama persis. Tidak ada lagi dua garis berbeda yang membingungkan.
        val arm = 20f * density
        val pad = 1f * density
        drawCorner(canvas, r.left + pad, r.top + pad, arm, arm)
        drawCorner(canvas, r.right - pad, r.top + pad, -arm, arm)
        drawCorner(canvas, r.left + pad, r.bottom - pad, arm, -arm)
        drawCorner(canvas, r.right - pad, r.bottom - pad, -arm, -arm)

        // Cincin fokus.
        if (focusAlpha > 0.01f) {
            focusPaint.alpha = (255 * focusAlpha).toInt().coerceIn(0, 255)
            canvas.drawCircle(focusX, focusY, 34f * density, focusPaint)
        }
    }

    private fun drawCorner(canvas: Canvas, x: Float, y: Float, dx: Float, dy: Float) {
        canvas.drawLine(x, y, x + dx, y, cornerPaint)
        canvas.drawLine(x, y, x, y + dy, cornerPaint)
    }
}
