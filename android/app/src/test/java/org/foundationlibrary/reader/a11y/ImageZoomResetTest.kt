package org.foundationlibrary.reader.a11y

import android.app.Application
import android.content.Context
import android.webkit.WebView
import androidx.test.core.app.ApplicationProvider
import org.foundationlibrary.reader.WebImageZoom
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/**
 * REM-016.3: "0" in the image viewer returns to the fitted size. On the A54 it
 * crashed the app, because WebView refuses a zoom factor of 0.01 or less.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class ImageZoomResetTest {
    /** Checks zoom factors as the platform WebView does, and zooms out [steps] times. */
    private class PlatformLikeWebView(context: Context, private val steps: Int) : WebView(context) {
        var zoomOuts = 0

        override fun zoomBy(zoomFactor: Float) {
            require(zoomFactor > 0.01f) { "zoomFactor must be greater than 0.01." }
            require(zoomFactor < 100.0f) { "zoomFactor must be less than 100." }
        }

        override fun zoomOut(): Boolean {
            zoomOuts++
            return zoomOuts <= steps
        }
    }

    private val context: Context = ApplicationProvider.getApplicationContext()

    @Test
    fun resettingZoomsOutUntilTheImageFitsWithoutCrashing() {
        val view = PlatformLikeWebView(context, steps = 3)
        WebImageZoom(view).reset()
        // Three steps out, then the one WebView refuses at the fitted size.
        assertEquals(4, view.zoomOuts)
    }

    @Test
    fun resettingAnImageThatAlreadyFitsAsksOnce() {
        val view = PlatformLikeWebView(context, steps = 0)
        WebImageZoom(view).reset()
        assertEquals(1, view.zoomOuts)
    }

    @Test
    fun resettingStopsEvenIfWebViewNeverSaysItFits() {
        val view = PlatformLikeWebView(context, steps = Int.MAX_VALUE)
        WebImageZoom(view).reset()
        assertEquals(WebImageZoom.MAX_RESET_STEPS, view.zoomOuts)
    }
}
