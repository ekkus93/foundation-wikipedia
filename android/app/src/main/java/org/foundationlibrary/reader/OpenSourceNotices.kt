package org.foundationlibrary.reader

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** Written by scripts/generate_third_party_notices.py. */
internal const val NOTICES_ASSET = "third_party_notices.txt"

/** Longest piece of the notices laid out as one list item. */
internal const val MAX_NOTICE_BLOCK = 4_000

/** The notices as paragraphs, long ones split between lines, for a lazy list. */
internal fun noticeBlocks(text: String): List<String> =
    text.trimEnd().split("\n\n").flatMap { paragraph ->
        val blocks = mutableListOf<String>()
        val block = StringBuilder()
        for (line in paragraph.split('\n')) {
            if (block.isNotEmpty() && block.length + line.length >= MAX_NOTICE_BLOCK) {
                blocks += block.toString()
                block.clear()
            } else if (block.isNotEmpty()) {
                block.append('\n')
            }
            block.append(line)
        }
        blocks += block.toString()
        blocks
    }

/**
 * REM-019.4: Settings › About › Open-source licences. The notices are an asset
 * of the app, so they show with no connection.
 */
@Composable
fun OpenSourceLicences() {
    var open by rememberSaveable { mutableStateOf(false) }
    PaperButton(onClick = { open = true }) { Text("Open-source licences") }
    if (!open) return
    val context = LocalContext.current
    var blocks by remember { mutableStateOf<List<String>?>(null) }
    LaunchedEffect(Unit) {
        blocks = withContext(Dispatchers.IO) {
            try {
                noticeBlocks(context.assets.open(NOTICES_ASSET).bufferedReader().use { it.readText() })
            } catch (failure: java.io.IOException) {
                listOf("The licence notices could not be read.")
            }
        }
    }
    Dialog(
        onDismissRequest = { open = false },
        properties = DialogProperties(usePlatformDefaultWidth = false),
    ) {
        Surface(
            modifier = Modifier.fillMaxSize().focusRing(),
            color = MaterialTheme.colorScheme.background,
        ) {
            Column(modifier = Modifier.safeDrawingPadding().padding(16.dp)) {
                Text(
                    "Open-source licences",
                    style = MaterialTheme.typography.titleLarge,
                    modifier = Modifier.semantics { heading() },
                )
                PaperButton(onClick = { open = false }, modifier = Modifier.padding(vertical = 8.dp)) { Text("Close") }
                LazyColumn(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    items(blocks ?: listOf("Reading…")) { block ->
                        Text(block, style = MaterialTheme.typography.bodySmall)
                    }
                }
            }
        }
    }
}
