package org.foundationlibrary.reader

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

/** One image credit as a line of text, the same wording as the desktop. */
internal fun creditText(credit: PackCredit): String = buildString {
    if (credit.file.isNotEmpty()) append(credit.file).append(": ")
    append(credit.creator.ifBlank { "Creator not stated" })
    append(" · ")
    append(credit.license.ifBlank { "licence not stated" })
    if (credit.sourceLink.isNotEmpty()) append(" · Source: ").append(credit.sourceLink)
    if (credit.note.isNotEmpty()) append(' ').append(credit.note)
}

/**
 * SEC-002: "Licence and credits" for an installed pack — the text licence it
 * declares and the credit of every image in it, read from the verified pack
 * on this device, so it works with no connection. Links are shown as text.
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
        Text(
            "Article text: ${notices.licenseName}." +
                if (notices.licenseLink.isNotEmpty()) " Licence terms: ${notices.licenseLink}" else "",
            style = MaterialTheme.typography.bodyMedium,
        )
        Text(
            "Image credits",
            style = MaterialTheme.typography.titleSmall,
            modifier = Modifier.semantics { heading() },
        )
        val total = notices.totalCredits.toLong()
        if (total == 0L) {
            Text("This pack has no images.")
        } else {
            Text(
                "$total image credit${if (total == 1L) "" else "s"}. Showing ${credits.size}." +
                    (if (credits.size < total) " “Show more” at the end of the list adds the next ones." else "") +
                    if (notices.truncated) " This pack has more credits than can be listed here." else "",
            )
            for (credit in credits) {
                Text(
                    creditText(credit),
                    style = MaterialTheme.typography.bodySmall,
                    modifier = Modifier.padding(top = 6.dp),
                )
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
