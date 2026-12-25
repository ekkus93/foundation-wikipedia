package org.foundationlibrary.reader

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import org.foundationlibrary.reader.rust.RustOfflineLibrary
import uniffi.wiki_ffi.PackCredit
import uniffi.wiki_ffi.PackNotices

/** Credits fetched per page. */
private const val NOTICE_PAGE = 50

/** Who made an image and under what licence, the same wording as the desktop. */
internal fun creditByline(credit: PackCredit): String =
    credit.creator.ifBlank { "Creator not stated" } + " · " +
        credit.license.ifBlank { "licence not stated" }

/** The host a link may be opened at in a browser; null when [link] is not a web address. */
internal fun linkHost(link: String): String? = try {
    val uri = java.net.URI(link)
    uri.host?.takeIf { uri.scheme == "https" || uri.scheme == "http" }
} catch (_: java.net.URISyntaxException) {
    // A file name can hold characters a URI may not; a browser takes them.
    Regex("^https?://([^/?#\\s]+)/\\S*$").find(link)?.groupValues?.get(1)
}

/** Whether Work offline is on where this is shown; on unless said otherwise. */
internal val LocalWorkOffline = compositionLocalOf { true }

/**
 * A credit's or licence's address. With Work offline off it is a link that
 * opens in the browser, under the rules the reader's outside links follow;
 * otherwise (and when it is not a web address) the whole address, to select
 * and copy.
 */
@Composable
internal fun CreditLink(label: String, link: String, of: String) {
    val context = LocalContext.current
    val host = linkHost(link)
    if (LocalWorkOffline.current || host == null) {
        SelectionContainer {
            Text(
                "$label: $link",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        return
    }
    var problem by remember(link) { mutableStateOf<String?>(null) }
    LinkButton(
        // TalkBack hears which image this one is for.
        modifier = Modifier.semantics { contentDescription = "$label: $host, $of" },
        onClick = {
            val preferences = context.getSharedPreferences(ReaderOfflinePreference.FILE, Context.MODE_PRIVATE)
            val gate = outsideLinkGate(
                link,
                workingOffline = false,
                network = currentDownloadNetwork(context),
                allowMobileData = OfficialPackPreference.mobileDataAllowed(
                    preferences.getString(OfficialPackPreference.MOBILE_DATA_KEY, null),
                ),
            )
            problem = when (gate) {
                is OutsideLink.Refuse -> gate.message
                is OutsideLink.Offer -> try {
                    context.startActivity(
                        Intent(Intent.ACTION_VIEW, Uri.parse(gate.url)).addCategory(Intent.CATEGORY_BROWSABLE),
                    )
                    null
                } catch (_: ActivityNotFoundException) {
                    "No browser is available."
                }
            }
        },
    ) { Text("$label: $host", style = MaterialTheme.typography.labelLarge) }
    problem?.let { ErrorLine(it) }
}

/** One image's credit: its file, who made it under what licence, where from. */
@Composable
internal fun CreditEntry(credit: PackCredit) {
    val quiet = MaterialTheme.colorScheme.onSurfaceVariant
    Column(
        modifier = Modifier.fillMaxWidth().padding(vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        if (credit.file.isNotEmpty()) {
            Text(credit.file, style = MaterialTheme.typography.bodySmall.copy(fontWeight = FontWeight.SemiBold))
        }
        Text(creditByline(credit), style = MaterialTheme.typography.bodySmall, color = quiet)
        if (credit.note.isNotEmpty()) {
            Text(credit.note, style = MaterialTheme.typography.bodySmall, color = quiet)
        }
        if (credit.sourceLink.isNotEmpty()) CreditLink("Source", credit.sourceLink, credit.file)
    }
}

/**
 * SEC-002: "Licence and credits" for an installed pack — the text licence it
 * declares and the credit of every image in it, read from the verified pack
 * on this device, so it works with no connection.
 */
@Composable
fun PackNoticesToggle(library: RustOfflineLibrary?, digest: String, name: String) {
    var open by remember(digest) { mutableStateOf(false) }
    val label = if (open) "Hide licence and credits" else "Licence and credits"
    DisclosureButton(
        open = open,
        onClick = { open = !open },
        enabled = library != null,
        // QA-001: which pack, when several are listed.
        modifier = Modifier.semantics { contentDescription = "$label of $name" },
    ) {
        Text(label)
    }
    if (open && library != null) PackNoticesPanel(library, digest)
}

@Composable
private fun PackNoticesPanel(library: RustOfflineLibrary, digest: String) {
    val scope = rememberCoroutineScope()
    var first by remember(digest) { mutableStateOf<PackNotices?>(null) }
    var credits by remember(digest) { mutableStateOf<List<PackCredit>>(emptyList()) }
    var error by remember(digest) { mutableStateOf<String?>(null) }
    var busy by remember(digest) { mutableStateOf(false) }

    suspend fun load(offset: Int) {
        busy = true
        try {
            val page = library.packNotices(digest, offset.toLong(), NOTICE_PAGE)
            if (first == null) first = page
            credits = if (offset == 0) page.credits else credits + page.credits
            error = null
        } catch (failure: Exception) {
            failure.rethrowIfCancelled()
            error = "The licence and credits could not be read. ${packErrorMessage(failure)}"
        } finally {
            busy = false
        }
    }

    LaunchedEffect(digest) { load(0) }

    Column(
        modifier = Modifier.fillMaxWidth().padding(bottom = 8.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        HairlineDivider()
        error?.let { ResultLines(it, error = true) }
        val notices = first
        if (notices == null) {
            if (error == null) Text("Reading the pack…")
            return@Column
        }
        Text("Article text: ${notices.licenseName}.", style = MaterialTheme.typography.bodyMedium)
        if (notices.licenseLink.isNotEmpty()) {
            CreditLink("Licence terms", notices.licenseLink, "article text")
        }
        Text(
            "Image credits",
            style = MaterialTheme.typography.titleSmall,
            modifier = Modifier.semantics { heading() },
        )
        val total = notices.totalCredits.toLong()
        if (total == 0L) {
            Note("This pack has no images.")
        } else {
            Note(
                "$total image credit${if (total == 1L) "" else "s"}. Showing ${credits.size}." +
                    (if (credits.size < total) " “Show more” at the end of the list adds the next ones." else "") +
                    if (notices.truncated) " This pack has more credits than can be listed here." else "",
            )
            // One column, so that the panel's spacing does not add to the entries'.
            Column {
                credits.forEachIndexed { index, credit ->
                    if (index > 0) HairlineDivider()
                    CreditEntry(credit)
                }
            }
            if (credits.size < total) {
                PaperButton(enabled = !busy, onClick = { scope.launch { load(credits.size) } }) {
                    Text("Show more")
                }
            }
        }
        Text(
            "These come from the pack on this device and need no connection. " +
                "The same credits end every article.",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(top = 6.dp),
        )
    }
}
