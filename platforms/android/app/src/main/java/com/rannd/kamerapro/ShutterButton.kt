package com.rannd.kamerapro

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.util.AttributeSet
import android.view.View

/**
 * Tombol rana khas kamera:
 * - lingkaran putih saat siap memotret,
 * - kotak merah saat sedang merekam video,
 * - abu-abu saat sedang memproses foto.
 */
class ShutterButton @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
) : View(context, attrs) {
    var isRecording: Boolean = false
        set(value) {
            field = value
            invalidate()
        }

    var isBusy: Boolean = false
        set(value) {
            field = value
            invalidate()
        }

    private val density = resources.displayMetrics.density
    private val ringPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.WHITE
        style = Paint.Style.STROKE
        strokeWidth = 3f * density
    }
    private val innerPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.WHITE
        style = Paint.Style.FILL
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val cx = width / 2f
        val cy = height / 2f
        val r = minOf(width, height) / 2f - 4f * density
        if (r <= 0f) return

        canvas.drawCircle(cx, cy, r, ringPaint)

        when {
            isBusy -> {
                innerPaint.color = Color.parseColor("#888888")
                canvas.drawCircle(cx, cy, r * 0.55f, innerPaint)
            }
            isRecording -> {
                innerPaint.color = Color.parseColor("#E53935")
                val half = r * 0.34f
                canvas.drawRoundRect(cx - half, cy - half, cx + half, cy + half, 6f * density, 6f * density, innerPaint)
            }
            else -> {
                innerPaint.color = Color.WHITE
                canvas.drawCircle(cx, cy, r * 0.72f, innerPaint)
            }
        }
    }
}
