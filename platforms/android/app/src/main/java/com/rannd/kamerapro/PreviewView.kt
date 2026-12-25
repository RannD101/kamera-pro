package com.rannd.kamerapro

import android.content.Context
import android.util.AttributeSet
import android.view.SurfaceView
import kotlin.math.max
import kotlin.math.min

/**
 * SurfaceView preview yang menjaga rasio aspek preview kamera.
 * Tanpa ini gambar preview akan teregang mengikuti layar yang tinggi.
 */
class PreviewView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
) : SurfaceView(context, attrs) {
    /** Rasio lebar:tinggi dalam orientasi layar (mis. 0.5625 untuk 9:16). 0 = penuh. */
    var aspectRatio: Float = 0f
        set(value) {
            field = value
            requestLayout()
        }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val w = MeasureSpec.getSize(widthMeasureSpec)
        val h = MeasureSpec.getSize(heightMeasureSpec)
        if (aspectRatio <= 0f || w == 0 || h == 0) {
            setMeasuredDimension(w, h)
            return
        }
        var mw = w
        var mh = (w / aspectRatio).toInt()
        if (mh > h) {
            mh = h
            mw = (h * aspectRatio).toInt()
        }
        setMeasuredDimension(min(max(mw, 1), w), min(max(mh, 1), h))
    }
}
