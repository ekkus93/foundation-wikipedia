package org.foundationlibrary.reader

import android.webkit.WebSettings

/**
 * SEC-001: the settings every article and image WebView runs with. Article
 * HTML comes from packs and Wikipedia, so it gets no script, no storage, no
 * file or content access, no network of its own (live pages are let out
 * one request at a time by the reader) and no pop-up windows. There is no
 * JavaScript bridge: nothing in a page can call the app.
 */
object ReaderWebViewPolicy {
    fun lockDown(settings: WebSettings) {
        settings.javaScriptEnabled = false
        settings.javaScriptCanOpenWindowsAutomatically = false
        settings.domStorageEnabled = false
        settings.allowFileAccess = false
        settings.allowContentAccess = false
        settings.blockNetworkLoads = true
        // Safe Browsing asks Google about addresses the page loads. Article
        // pages are served by the app and run no script, live images come
        // only from Wikimedia, and outside links open in the browser.
        settings.safeBrowsingEnabled = false
        settings.mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
        settings.setSupportMultipleWindows(false)
    }
}
