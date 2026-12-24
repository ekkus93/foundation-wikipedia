package org.foundationlibrary.reader

import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.compose.foundation.background
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import org.foundationlibrary.reader.rust.RustOfflineLibrary

internal const val IMAGE_VIEWER_TAG = "image-viewer"

/** The viewer page's CSS background for a theme colour (opaque, `#rrggbb`). */
internal fun viewerBackgroundCss(argb: Int): String = "#%06x".format(argb and 0xFFFFFF)

/**
 * MOB-002 full-screen image: one pack image, alone on the screen, that the
 * reader can pinch to zoom and drag. It is drawn by a second WebView as
 * locked down as the article's (no scripts, storage, files or network): the
 * client answers only the viewer page and that one verified pack image, so a
 * vector diagram stays sharp at any zoom.
 */
@Composable
fun ImageViewer(
    digest: String,
    library: RustOfflineLibrary?,
    onClose: () -> Unit,
) {
    // The app's own paper colour, so the viewer follows the light or dark theme.
    val backgroundColor = MaterialTheme.colorScheme.background
    var web by remember { mutableStateOf<WebView?>(null) }
    val focus = remember { FocusRequester() }
    Dialog(
        onDismissRequest = onClose,
        properties = DialogProperties(usePlatformDefaultWidth = false),
    ) {
        Box(
            modifier = Modifier.fillMaxSize()
                .background(backgroundColor)
                .safeDrawingPadding()
                .focusRing()
                // The keys reach here from the image and from Close.
                .zoomKeys { web?.let(::WebImageZoom) }
                .testTag(IMAGE_VIEWER_TAG)
                .semantics { paneTitle = "Image, full screen. Pinch, or press plus, minus or 0, to zoom." },
        ) {
            // The image takes focus when the viewer opens, so the keys work at once.
            Box(
                modifier = Modifier.fillMaxSize()
                    .focusRequester(focus)
                    .testTag(IMAGE_AREA_TAG)
                    // Named, as anything that takes focus must be.
                    .semantics { contentDescription = "Keyboard zoom: plus, minus, 0 and arrows" }
                    .focusable(),
            )
            LaunchedEffect(Unit) { focus.requestFocus() }
            AndroidView(
                modifier = Modifier.fillMaxSize(),
                factory = { viewContext ->
                    WebView(viewContext).apply {
                        // AndroidView's default wrap-content height would make
                        // the page's 100% height zero, and the image with it.
                        layoutParams = android.view.ViewGroup.LayoutParams(
                            android.view.ViewGroup.LayoutParams.MATCH_PARENT,
                            android.view.ViewGroup.LayoutParams.MATCH_PARENT,
                        )
                        ReaderWebViewPolicy.lockDown(settings)
                        // Pinch and double-tap zoom, without on-screen buttons.
                        settings.setSupportZoom(true)
                        settings.builtInZoomControls = true
                        settings.displayZoomControls = false
                        settings.useWideViewPort = true
                        contentDescription = "Image"
                        // Focus stays with the viewer, which handles the keys.
                        isFocusable = false
                        isFocusableInTouchMode = false
                        web = this
                        setBackgroundColor(backgroundColor.toArgb())
                    }
                },
                update = { view ->
                    val url = ReaderLinks.viewerUrl(digest)
                    val html = ReaderLinks.viewerDocument(digest, viewerBackgroundCss(backgroundColor.toArgb()))
                    view.webViewClient = object : WebViewClient() {
                        // Nothing in the viewer leads anywhere.
                        override fun shouldOverrideUrlLoading(
                            view: WebView?,
                            request: WebResourceRequest?,
                        ): Boolean = true

                        override fun shouldInterceptRequest(
                            view: WebView?,
                            request: WebResourceRequest?,
                        ): WebResourceResponse {
                            val asked = request?.url?.toString() ?: return refuseResource()
                            if (ReaderLinks.isDocumentRequest(asked, request.isForMainFrame, url)) {
                                return documentResponse(html)
                            }
                            // Only the image being viewed.
                            if (ReaderLinks.imageDigest(asked, request.isForMainFrame) != digest) {
                                return refuseResource()
                            }
                            return imageResponse(library, digest)
                        }
                    }
                    view.setBackgroundColor(backgroundColor.toArgb())
                    if (view.tag != html) {
                        view.tag = html
                        view.loadUrl(url)
                    }
                },
            )
            PaperButton(
                onClick = onClose,
                modifier = Modifier.align(Alignment.TopEnd).padding(12.dp),
                icon = Icons.Filled.Close,
            ) { Text("Close") }
        }
    }
}

/** The keyboard's zooming and moving, done by the viewer's WebView. */
internal class WebImageZoom(private val view: WebView) : ZoomTarget {
    companion object {
        /** A bound on reset, in case WebView never reports the fitted size. */
        const val MAX_RESET_STEPS = 50
    }

    override fun zoomIn() {
        view.zoomIn()
    }

    override fun zoomOut() {
        view.zoomOut()
    }

    // Back to the fitted size: WebView's zoomOut() returns false once it can
    // go no further. (zoomBy() refuses factors of 0.01 or less, so it cannot
    // jump there in one call.)
    override fun reset() {
        repeat(MAX_RESET_STEPS) { if (!view.zoomOut()) return }
    }

    override fun pan(right: Int, down: Int): Boolean {
        val can = (right != 0 && view.canScrollHorizontally(right)) ||
            (down != 0 && view.canScrollVertically(down))
        if (can) view.scrollBy(right * view.width / 5, down * view.height / 5)
        return can
    }
}
