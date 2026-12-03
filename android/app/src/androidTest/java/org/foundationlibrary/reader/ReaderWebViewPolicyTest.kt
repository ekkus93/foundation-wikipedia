package org.foundationlibrary.reader

import android.webkit.WebSettings
import android.webkit.WebView
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * SEC-001: the reader's WebView settings, read back from a real WebView.
 * A change that let page script run or reach files, content, storage or the
 * network would fail here, not only in review.
 */
@RunWith(AndroidJUnit4::class)
class ReaderWebViewPolicyTest {
    @Test
    fun articleWebViewsRunNoScriptAndReachNothingOfTheirOwn() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        instrumentation.runOnMainSync {
            val view = WebView(instrumentation.targetContext)
            ReaderWebViewPolicy.lockDown(view.settings)
            val settings = view.settings
            assertFalse(settings.javaScriptEnabled)
            assertFalse(settings.javaScriptCanOpenWindowsAutomatically)
            assertFalse(settings.domStorageEnabled)
            assertFalse(settings.allowFileAccess)
            assertFalse(settings.allowContentAccess)
            assertTrue(settings.blockNetworkLoads)
            assertEquals(WebSettings.MIXED_CONTENT_NEVER_ALLOW, settings.mixedContentMode)
            assertFalse(settings.supportMultipleWindows())
            view.destroy()
        }
    }
}
