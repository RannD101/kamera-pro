package com.rannd.kamerapro

import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.util.AttributeSet
import android.view.View

/**
 * Garis bantuan komposisi yang digambar di atas preview kamera.
 * Sama dengan mode grid di inti Rust: off, thirds, golden, square.
 */
class GridOverlayView(context: Context, attrs: AttributeSet?) : View(context, attrs) {
    var kind: String = "off"
        set(value) {
            field = value
            invalidate()
        }

    private val paint = Paint().apply {
        color = 0xCCFFFFFF.toInt()
        strokeWidth = 2f
        style = Paint.Style.STROKE
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val w = width.toFloat()
        val h = height.toFloat()
        if (w <= 0f || h <= 0f) return
        when (kind) {
            "thirds" -> {
                canvas.drawLine(w / 3f, 0f, w / 3f, h, paint)
                canvas.drawLine(2f * w / 3f, 0f, 2f * w / 3f, h, paint)
                canvas.drawLine(0f, h / 3f, w, h / 3f, paint)
                canvas.drawLine(0f, 2f * h / 3f, w, 2f * h / 3f, paint)
            }
            "golden" -> {
                val a = 0.381966f
                val b = 0.618034f
                canvas.drawLine(w * a, 0f, w * a, h, paint)
                canvas.drawLine(w * b, 0f, w * b, h, paint)
                canvas.drawLine(0f, h * a, w, h * a, paint)
                canvas.drawLine(0f, h * b, w, h * b, paint)
            }
            "square" -> {
                val side = minOf(w, h)
                val left = (w - side) / 2f
                val top = (h - side) / 2f
                canvas.drawRect(left, top, left + side, top + side, paint)
            }
        }
    }
}
