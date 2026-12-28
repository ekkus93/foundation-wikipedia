package org.foundationlibrary.reader

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import uniffi.wiki_ffi.LibraryPack
import uniffi.wiki_ffi.RepairAction
import uniffi.wiki_ffi.RepairKind
import uniffi.wiki_ffi.VolumeStatus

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
        ErrorText(text, style = MaterialTheme.typography.bodyMedium)
    }
}

/** [ResultLines] on its own quiet card, announced when it changes. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun ResultCard(
    text: String,
    error: Boolean,
    onDismiss: (() -> Unit)? = null,
    /** REM-021: continue the import the person stopped. */
    onContinue: (() -> Unit)? = null,
    continueEnabled: Boolean = true,
) {
    AppCard(Modifier.fillMaxWidth().semantics { liveRegion = LiveRegionMode.Polite }) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            ResultLines(text, error)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                if (onContinue != null) {
                    PaperButton(onClick = onContinue, enabled = continueEnabled) {
                        Text(stringResource(R.string.import_continue))
                    }
                }
                if (onDismiss != null) {
                    PaperButton(onClick = onDismiss) {
                        Text(stringResource(R.string.pack_notice_dismiss))
                    }
                }
            }
        }
    }
}

/**
 * An article pack's images: its one-line state, then a compact list of the
 * volumes with what can be done about each. With several absent the list is
 * behind "Show volumes", so one row does not fill the screen. The states and
 * actions themselves come from Rust.
 */
@Composable
internal fun ImageVolumesStatus(
    pack: LibraryPack,
    /** Catalog pack ID of each volume that can be downloaded, by lineage. */
    volumeIds: Map<String, String?>,
    enabled: Boolean,
    onPickFile: () -> Unit,
    onDownload: (packId: String) -> Unit,
    /** The download under way, if any. */
    progress: DownloadProgress? = null,
    /** Open the volume list: the user came here to act on it. */
    showVolumes: Boolean = false,
) {
    val several = ImageAvailabilityText.volumesSummary(pack.textInstalled, pack.volumes)
    var open by rememberSaveable(pack.digest) { mutableStateOf(false) }
    LaunchedEffect(showVolumes) { if (showVolumes) open = true }
    val line = several ?: ImageAvailabilityText.summary(pack.textInstalled, pack.imagesComplete)
    line?.let {
        Text(
            it,
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
    if (several != null) {
        DisclosureButton(
            open = open,
            onClick = { open = !open },
            // QA-001: which pack, when several are listed.
            modifier = Modifier.semantics {
                contentDescription = "${if (open) "Hide" else "Show"} volumes of ${pack.packId}"
            },
        ) { Text(if (open) "Hide volumes" else "Show volumes") }
        if (!open) return
    }
    val actions = pack.repairActions.groupBy { it.lineage }
    val states = pack.volumes.associate { it.lineage to it.status }
    // Opened from "Show volumes", all of them; otherwise those not present.
    val rows = (states.keys + actions.keys).filter {
        several != null || states[it] != VolumeStatus.PRESENT || it in actions
    }
    if (rows.isEmpty()) return
    val unlisted = pack.repairActions.any {
        it.kind == RepairKind.DOWNLOAD_OFFICIAL_VOLUME && volumeIds[it.lineage] == null
    }
    if (unlisted) {
        Text(ImageAvailabilityText.REFRESH_CATALOG_HINT, style = MaterialTheme.typography.bodySmall)
    }
    AppCard(Modifier.fillMaxWidth()) {
        rows.forEachIndexed { index, lineage ->
            if (index > 0) HairlineDivider()
            val packId = volumeIds[lineage]
            VolumeRow(
                lineage,
                states[lineage],
                actions[lineage].orEmpty(),
                packId,
                progress?.takeIf { it.packId == packId },
                enabled,
                onPickFile,
                onDownload,
            )
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun VolumeRow(
    lineage: String,
    status: VolumeStatus?,
    actions: List<RepairAction>,
    packId: String?,
    progress: DownloadProgress?,
    enabled: Boolean,
    onPickFile: () -> Unit,
    onDownload: (String) -> Unit,
) {
    FlowRow(
        modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp)
            .padding(horizontal = 12.dp, vertical = 4.dp),
        horizontalArrangement = Arrangement.SpaceBetween,
        itemVerticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.padding(vertical = 4.dp)) {
            Text(lineage, style = MaterialTheme.typography.bodySmall)
            val state = if (progress != null) {
                val percent = if (progress.total > 0) progress.done * 100 / progress.total else 0
                "Downloading $percent%"
            } else {
                status?.let(ImageAvailabilityText::stateLabel)
            }
            state?.let {
                Text(
                    it,
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        Row(
            horizontalArrangement = Arrangement.spacedBy(4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            // The quiet ways first, so the small button is at the row's end.
            for (action in actions.sortedBy { it.kind == RepairKind.DOWNLOAD_OFFICIAL_VOLUME }) {
                val label = ImageAvailabilityText.actionLabel(action)
                val described = Modifier.semantics { contentDescription = label }
                if (ImageAvailabilityText.usesFilePicker(action.kind)) {
                    LinkButton(onClick = onPickFile, enabled = enabled, modifier = described) {
                        val restore = action.kind == RepairKind.RESTORE_VOLUME_FILE
                        Text(if (restore) "Restore" else "Import")
                    }
                } else if (packId != null && progress == null) {
                    TintButton(
                        onClick = { onDownload(packId) },
                        enabled = enabled,
                        modifier = described,
                    ) { Text("Get") }
                }
            }
        }
    }
}
