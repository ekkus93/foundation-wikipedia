package org.foundationlibrary.reader

import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

/** The updates card's buttons: with two or more, all at once is the key action. */
@Composable
internal fun UpdatesActions(
    hero: Boolean,
    count: Int,
    canUpdateAll: Boolean,
    onUpdateAll: () -> Unit,
    onShow: () -> Unit,
) {
    val show = stringResource(R.string.update_all_show)
    if (count > 1) {
        AttentionAction(hero, onClick = onUpdateAll, enabled = canUpdateAll) {
            Text(stringResource(R.string.update_all))
        }
        SecondaryAction(hero, onClick = onShow, modifier = Modifier.fillMaxWidth()) { Text(show) }
    } else {
        AttentionAction(hero, onClick = onShow) { Text(show) }
    }
}

/**
 * The one review of an Update all, in place of a review per pack. The totals
 * come first, then what is checked, then the packs by name. Nothing starts
 * unless it is confirmed.
 */
@Composable
internal fun UpdateAllDialog(plan: UpdateAllPlan, onDismiss: () -> Unit, onConfirm: () -> Unit) {
    val count = plan.items.size
    val shape = RoundedCornerShape(24.dp)
    AlertDialog(
        modifier = Modifier.focusRing()
            .border(1.dp, MaterialTheme.colorScheme.outlineVariant, shape),
        onDismissRequest = onDismiss,
        shape = shape,
        containerColor = MaterialTheme.colorScheme.surfaceContainerLowest,
        tonalElevation = 0.dp,
        title = { Text(pluralStringResource(R.plurals.update_all_review_title, count, count)) },
        text = {
            Column(
                Modifier.verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text(stringResource(R.string.update_all_download, formatStorage(plan.downloadBytes)))
                Text(
                    stringResource(
                        R.string.update_all_space,
                        formatStorage(plan.extraBytes),
                        formatStorage(plan.freeBytes),
                    ),
                )
                if (plan.nothingFits) {
                    ErrorLine(stringResource(R.string.update_all_nothing_fits))
                } else if (plan.mayNotFit) {
                    ErrorLine(stringResource(R.string.update_all_may_not_fit))
                }
                if (plan.mobileData) Text(stringResource(R.string.update_all_mobile))
                if (plan.leftOut.isNotEmpty()) {
                    ErrorLine(
                        stringResource(R.string.update_all_left_out, plan.leftOut.joinToString()),
                    )
                }
                Text(stringResource(R.string.update_all_source, plan.publisher, plan.generated))
                if (plan.withImages > 0) Text(stringResource(R.string.update_all_images))
                Text(stringResource(R.string.update_all_how))
                for (item in plan.items) {
                    Text(
                        stringResource(
                            R.string.update_all_item,
                            item.title,
                            item.previousVersion.toString(),
                            item.version.toString(),
                            formatStorage(item.downloadBytes),
                        ),
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
            }
        },
        confirmButton = {
            AccentButton(onClick = onConfirm, enabled = count > 0 && !plan.nothingFits) {
                Text(pluralStringResource(R.plurals.update_all_confirm, count, count))
            }
        },
        dismissButton = {
            PaperButton(onClick = onDismiss) { Text(stringResource(R.string.update_all_cancel)) }
        },
    )
}

/**
 * A running Update all. Only the "n of m" heading is announced as it changes;
 * the byte count is there to be read, not spoken.
 */
@Composable
internal fun UpdateProgress(run: FolderImportRun.State, hero: Boolean, onStop: () -> Unit) {
    val update = run.update ?: return
    run.message?.let {
        AttentionTitle(it, Modifier.semantics { liveRegion = LiveRegionMode.Polite })
    }
    update.title?.let { Text(it, style = MaterialTheme.typography.bodyMedium) }
    val bar = stringResource(R.string.update_all_progress_bar)
    ThinProgress(
        run.progress?.let { (done, total) ->
            val current = if (update.downloadTotal > 0) {
                update.downloaded.toFloat() / update.downloadTotal
            } else {
                0f
            }
            if (total > 0) (done + current.coerceIn(0f, 1f)) / total else 0f
        },
        Modifier.semantics { contentDescription = bar },
    )
    if (update.downloadTotal > 0) {
        Text(
            stringResource(
                R.string.update_all_bytes,
                formatStorage(update.downloaded),
                formatStorage(update.downloadTotal),
            ),
            style = MaterialTheme.typography.bodySmall,
        )
    }
    Text(stringResource(R.string.update_all_background), style = MaterialTheme.typography.bodySmall)
    SecondaryAction(
        hero,
        onClick = onStop,
        enabled = !run.stopping,
        modifier = Modifier.fillMaxWidth(),
        icon = AppIcons.Stop,
    ) {
        Text(
            stringResource(
                if (run.stopping) R.string.update_all_stopping else R.string.update_all_stop,
            ),
        )
    }
}

/** An Update all that did not finish: retry or resume it, or forget it. */
@Composable
internal fun UpdateOwedControls(
    owed: FolderImportRun.UpdateState,
    enabled: Boolean,
    onResume: () -> Unit,
    onForget: () -> Unit,
    primary: Boolean = false,
) {
    val left = owed.failed + owed.waiting
    if (left > 0) {
        AttentionAction(primary, onClick = onResume, enabled = enabled) {
            Text(
                if (owed.waiting == 0) {
                    pluralStringResource(R.plurals.update_all_retry_failed, left, left)
                } else {
                    pluralStringResource(R.plurals.update_all_resume, left, left)
                },
            )
        }
    }
    SecondaryAction(primary, onClick = onForget, modifier = Modifier.fillMaxWidth()) {
        Text(stringResource(R.string.update_all_forget))
    }
}
