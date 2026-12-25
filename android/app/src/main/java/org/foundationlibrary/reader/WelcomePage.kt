package org.foundationlibrary.reader

import android.content.res.Resources
import uniffi.wiki_ffi.LibraryPack
import uniffi.wiki_ffi.PackKind

/*
 * The page the reader shows before an article is opened. What it says depends
 * on where the search looks, whether any pack is installed and whether Work
 * offline is on; all of its wording is in strings.xml. The page runs no
 * scripts: its link is answered by the app.
 */

internal const val MANAGE_PACKS_URL = "${ReaderLinks.ORIGIN}/.app/manage-packs"

/** The installed article packs that search reads. */
internal data class InstalledArticles(val packs: Int, val articles: Long)

internal fun installedArticles(packs: List<LibraryPack>): InstalledArticles {
    val read = packs.filter { it.kind == PackKind.ARTICLES && it.available }
    return InstalledArticles(read.size, read.sumOf { it.articles.toLong() })
}

internal data class WelcomeText(
    val paragraphs: List<String>,
    /** The words of the link to the pack manager, where the page offers one. */
    val packsLink: String? = null,
)

/**
 * [online] is where the search looks (never true while working offline);
 * [installed] is null while the library has not listed its packs.
 */
internal fun welcomeText(
    resources: Resources,
    online: Boolean,
    workingOffline: Boolean,
    installed: InstalledArticles?,
): WelcomeText {
    fun counted(id: Int, count: Int, vararg more: Any) = resources.getQuantityString(id, count, count, *more)
    if (online) {
        val packs = installed?.packs ?: 0
        return WelcomeText(
            listOf(
                resources.getString(R.string.welcome_online_lead),
                resources.getString(R.string.welcome_online_detail) + " " +
                    if (packs == 0) resources.getString(R.string.welcome_online_install)
                    else counted(R.plurals.welcome_online_installed, packs),
            ),
        )
    }
    val offline = if (workingOffline) resources.getString(R.string.welcome_work_offline) else null
    return when {
        installed == null -> WelcomeText(listOfNotNull(resources.getString(R.string.welcome_packs_unlisted), offline))
        installed.packs == 0 -> WelcomeText(
            listOfNotNull(
                resources.getString(R.string.welcome_no_packs),
                offline ?: resources.getString(R.string.welcome_no_packs_or_online),
            ),
            packsLink = resources.getString(R.string.welcome_packs_link),
        )
        else -> WelcomeText(
            listOf(
                counted(
                    R.plurals.welcome_search_packs,
                    installed.packs,
                    java.text.NumberFormat.getIntegerInstance().format(installed.articles),
                ),
                offline ?: resources.getString(R.string.welcome_switch_online),
            ),
        )
    }
}

private fun escape(text: String): String =
    text.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;").replace("\"", "&quot;")

internal fun welcomeHtml(dark: Boolean, text: WelcomeText): String {
    val body = text.paragraphs.joinToString("\n") { "<p>${escape(it)}</p>" } +
        (text.packsLink?.let { "\n<p><a href=\"$MANAGE_PACKS_URL\">${escape(it)}</a></p>" } ?: "")
    val theme = if (dark) " class=\"dark\"" else ""
    return """<!doctype html><html lang="en"$theme><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; font-src https://foundation.invalid">
<style>
@font-face{font-family:Literata;src:url(https://foundation.invalid/fonts/literata_regular.ttf)}
@font-face{font-family:Inter;font-weight:600;src:url(https://foundation.invalid/fonts/inter_semibold.ttf)}
html{background:#fbf8f1}:root.dark{background:#1b1d21}
body{margin:24px;font:17px/1.65 Literata,Georgia,serif;color:#1f2430}
:root.dark body{color:#e8e4da}
h1{font:400 28px Literata,Georgia,serif;border-bottom:1px solid #d5cfc3}
:root.dark h1{border-bottom-color:#45474c}
a{display:inline-flex;align-items:center;min-height:48px;font:600 15px Inter,sans-serif;color:#2f5a8a;text-decoration:none}
:root.dark a{color:#9dbbe0}
a:focus-visible{outline:3px solid currentColor;outline-offset:2px}
</style></head><body>
<h1>Foundation Library</h1>
$body
</body></html>
"""
}
