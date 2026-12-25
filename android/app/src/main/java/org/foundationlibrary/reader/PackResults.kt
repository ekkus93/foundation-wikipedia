package org.foundationlibrary.reader

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import uniffi.wiki_ffi.LibraryPack
import uniffi.wiki_ffi.RepairAction

/** What became of something: one icon beside its lines, a warning for an error. */
@Composable
internal fun ResultLines(text: String, error: Boolean, modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    Row(modifier, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Icon(
            if (error) Icons.Filled.Warning else Icons.Filled.Info,
            contentDescription = null,
            tint = if (error) scheme.error else scheme.onSurfaceVariant,
            modifier = Modifier.size(18.dp),
        )
        Text(text, style = MaterialTheme.typography.bodyMedium)
    }
}

/** [ResultLines] on its own quiet card, announced when it changes. */
@Composable
internal fun ResultCard(text: String, error: Boolean) {
    AppCard(Modifier.fillMaxWidth().semantics { liveRegion = LiveRegionMode.Polite }) {
        ResultLines(text, error, Modifier.padding(16.dp))
    }
}

/**
 * An article pack's images: its one-line state, then each absent volume and
 * what can be done about it. With several absent they are behind "Show
 * volumes", so one row does not fill the screen. The lines and actions
 * themselves come from Rust.
 */
@Composable
internal fun ImageVolumesStatus(
    pack: LibraryPack,
    volumeIds: Map<String, String?>,
    enabled: Boolean,
    onPickFile: () -> Unit,
    onDownload: (packId: String?) -> Unit,
) {
    val several = ImageAvailabilityText.volumesSummary(pack.textInstalled, pack.volumes)
    var open by rememberSaveable(pack.digest) { mutableStateOf(false) }
    val line = several ?: ImageAvailabilityText.summary(pack.textInstalled, pack.imagesComplete)
    line?.let {
        Text(
            it,
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
    if (several != null) {
        LinkButton(
            onClick = { open = !open },
            // QA-001: which pack, when several are listed.
            modifier = Modifier.semantics {
                contentDescription =
                    "${if (open) "Hide" else "Show"} volumes of ${pack.packId}"
            },
        ) { Text(if (open) "Hide volumes" else "Show volumes") }
        if (!open) return
    }
    for (volume in ImageAvailabilityText.volumeLines(pack.volumes)) {
        Text(volume, style = MaterialTheme.typography.bodyMedium)
    }
    for (action in pack.repairActions) {
        VolumeAction(action, volumeIds, enabled, onPickFile, onDownload)
    }
}

@Composable
private fun VolumeAction(
    action: RepairAction,
    volumeIds: Map<String, String?>,
    enabled: Boolean,
    onPickFile: () -> Unit,
    onDownload: (String?) -> Unit,
) {
    val label = ImageAvailabilityText.actionLabel(action)
    if (ImageAvailabilityText.usesFilePicker(action.kind)) {
        PaperButton(onClick = onPickFile, enabled = enabled, modifier = Modifier.fillMaxWidth()) {
            Text(label)
        }
        return
    }
    val packId = volumeIds[action.lineage]
    PaperButton(
        onClick = { onDownload(packId) },
        enabled = packId != null && enabled,
        modifier = Modifier.fillMaxWidth(),
    ) { Text(label) }
    if (packId == null) {
        Text(ImageAvailabilityText.REFRESH_CATALOG_HINT, style = MaterialTheme.typography.bodySmall)
    }
}
