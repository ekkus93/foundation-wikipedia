package org.foundationlibrary.reader

import kotlin.math.ceil

/*
 * What the app adds to an article page, which is built in Rust: its own style,
 * room for the floating toolbar below the last line, and the notice about
 * images that cannot be shown. The notice is part of the page, under the
 * title, so it scrolls with it and never covers anything. The page runs no
 * scripts: the notice's links are answered by the app, and its list of
 * volumes is a `details` element.
 */

internal const val MANAGE_IMAGES_URL = "${ReaderLinks.ORIGIN}/.app/manage-image-volumes"
internal const val DISMISS_NOTICE_URL = "${ReaderLinks.ORIGIN}/.app/dismiss-image-notice"

/** The page's own bottom padding (in the Rust style sheet), in CSS pixels. */
private const val PAGE_PADDING = 96

/** The room left between the last line and the toolbar. */
private const val TOOLBAR_GAP = 12

/**
 * The bottom padding of a page under a toolbar that covers [toolbarDp] of it.
 * A CSS pixel of the page is a dp.
 */
internal fun pageBottomPaddingDp(toolbarDp: Float): Int =
    maxOf(PAGE_PADDING, ceil(toolbarDp).toInt() + TOOLBAR_GAP)

private fun appStyle(bottom: Int): String =
    "body{padding-bottom:${bottom}px}" +
        // What a keyboard scrolls to is kept clear of the toolbar too.
        "html{scroll-padding-bottom:${bottom}px}" +
        // Selected text: a neutral highlight under readable text.
        "::selection{background:#cfccc2;color:#111113}" +
        ":root.dark ::selection{background:#5a5c66;color:#fff}" +
        ".foundation-image-note.foundation-image-unavailable" +
        "{border:1px solid var(--rule);background:transparent;color:var(--muted)}" +
        ".foundation-app-notice{border:1px solid var(--rule);border-radius:12px;" +
        "padding:.6em .9em .1em;margin:0 0 1.2em;font:14px/1.45 Inter,sans-serif}" +
        ".foundation-app-notice p{margin:0}" +
        ".foundation-app-notice a{display:inline-block;line-height:48px;margin-right:24px;font-weight:600}" +
        ".foundation-app-notice summary{line-height:48px;color:var(--muted)}" +
        ".foundation-app-notice ul{margin:0 0 .6em;padding-left:1.2em}"

/** [document] with the app's style after its own. */
internal fun withAppStyle(document: String, bottomPaddingDp: Int): String =
    document.replaceFirst("</head>", "<style>${appStyle(bottomPaddingDp)}</style></head>")

private fun escape(text: String): String =
    text.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;").replace("\"", "&quot;")

/**
 * REM-014: [document] saying, under its title, which images it cannot show and
 * where to fix that ([banner]), and what its pack deliberately left out
 * ([omittedLine]). Unchanged when there is nothing to say.
 */
internal fun withImageNotice(
    document: String,
    banner: ImageAvailabilityText.ArticleBanner?,
    omittedLine: String?,
): String {
    if (banner == null && omittedLine == null) return document
    val notice = buildString {
        append("<aside class=\"foundation-app-notice\"")
        if (banner != null) append(" aria-label=\"Images not available\"")
        append(">")
        if (banner != null) append("<p>${escape(banner.headline)}</p>")
        omittedLine?.let { append("<p>${escape(it)}</p>") }
        append("<p>")
        if (banner != null) append("<a href=\"$MANAGE_IMAGES_URL\">Manage image volumes</a>")
        append("<a href=\"$DISMISS_NOTICE_URL\" aria-label=\"Dismiss image notice\">Dismiss</a></p>")
        if (banner != null && banner.volumeLines.isNotEmpty()) {
            append("<details><summary>Show volumes</summary><ul>")
            banner.volumeLines.forEach { append("<li>${escape(it)}</li>") }
            append("</ul></details>")
        }
        append("</aside>")
    }
    // The first <main> is the page's own: the title before it is escaped.
    return document.replaceFirst("<main>", "$notice<main>")
}
