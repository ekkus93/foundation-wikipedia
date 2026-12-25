package org.foundationlibrary.reader

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.wiki_ffi.LibraryPack
import uniffi.wiki_ffi.PackCondition
import uniffi.wiki_ffi.PackKind
import uniffi.wiki_ffi.PackTrust
import uniffi.wiki_ffi.packTrustLabel

/**
 * REM-003.3: an installed pack that no longer verifies under this app's
 * publisher keys is shown as failed, with why and what to do, and is never
 * labelled as from a verified publisher; and it does not stop a library move.
 * The library reports such a pack as `VERIFICATION_FAILED` and
 * `FAILED_VERIFICATION` (crates/wiki-ffi, REM-003.2 tests); this checks
 * what the app does with that report.
 */
@RunWith(AndroidJUnit4::class)
class FailedPackUiTest {
    @get:Rule
    val compose = createComposeRule()

    private fun pack(
        digest: String,
        trust: PackTrust,
        condition: PackCondition,
    ) = LibraryPack(
        digest = digest,
        packId = "biology-01",
        kind = PackKind.ARTICLES,
        project = "enwiki",
        snapshot = "20261101",
        lineage = "enwiki/biology/01",
        version = 3u,
        trust = trust,
        trustLabel = "",
        articles = 480u,
        images = 0u,
        bytes = 12_000_000u,
        missingVolumes = emptyList(),
        volumes = emptyList(),
        textInstalled = true,
        imagesComplete = true,
        repairActions = emptyList(),
        available = condition == PackCondition.READY,
        condition = condition,
    )

    @Test
    fun aPackThatFailedVerificationIsShownAsFailedWithWhatToDo() {
        compose.setContent {
            InstalledPackStatus(
                pack("ab".repeat(32), PackTrust.VERIFICATION_FAILED, PackCondition.FAILED_VERIFICATION),
            )
        }
        val failedTag = packTrustTag(PackTrust.VERIFICATION_FAILED)
        // The first frame can be late on a slow or freshly installed device.
        compose.waitUntil(timeoutMillis = 10_000) {
            compose.onAllNodesWithTag(failedTag).fetchSemanticsNodes().isNotEmpty()
        }
        val failed = compose.onAllNodesWithTag(failedTag).fetchSemanticsNodes()
        assertTrue("failed-trust badges: ${failed.size}", failed.size == 1)
        val spoken = failed.single().config[SemanticsProperties.ContentDescription].single()
        assertTrue(spoken, spoken.startsWith("Trust status: ${packTrustLabel(PackTrust.VERIFICATION_FAILED)}."))
        assertTrue(
            compose.onAllNodesWithTag(packTrustTag(PackTrust.VERIFIED_PUBLISHER))
                .fetchSemanticsNodes().isEmpty(),
        )
        val note = conditionNote(PackCondition.FAILED_VERIFICATION)!!
        assertTrue(note.contains("failed verification with this app's publisher keys"))
        assertTrue(compose.onAllNodesWithText(note).fetchSemanticsNodes().isNotEmpty())
        assertTrue(compose.onAllNodesWithText("biology-01 · version 3").fetchSemanticsNodes().isNotEmpty())
    }

    @Test
    fun aReadyOfficialPackHasNoConditionNote() {
        compose.setContent {
            InstalledPackStatus(pack("cd".repeat(32), PackTrust.VERIFIED_PUBLISHER, PackCondition.READY))
        }
        val verified = packTrustTag(PackTrust.VERIFIED_PUBLISHER)
        compose.waitUntil(timeoutMillis = 10_000) {
            compose.onAllNodesWithTag(verified).fetchSemanticsNodes().isNotEmpty()
        }
        assertTrue(compose.onAllNodesWithTag(verified).fetchSemanticsNodes().size == 1)
        assertTrue(
            compose.onAllNodesWithText(conditionNote(PackCondition.FAILED_VERIFICATION)!!)
                .fetchSemanticsNodes().isEmpty(),
        )
    }

    @Test
    fun aPackThatAlreadyFailedDoesNotStopALibraryMove() {
        val ready = pack("aa".repeat(32), PackTrust.CUSTOM_INTEGRITY_VERIFIED, PackCondition.READY)
        val failed = pack("bb".repeat(32), PackTrust.VERIFICATION_FAILED, PackCondition.FAILED_VERIFICATION)
        val readBefore = setOf(ready.digest)
        // Read before and after; the failed pack stays failed: the move goes on.
        assertTrue(packsStillRead(readBefore, listOf(ready, failed)))
        // A pack read before that is not read after the copy stops the move.
        val lost = ready.copy(available = false, condition = PackCondition.DAMAGED)
        assertFalse(packsStillRead(readBefore, listOf(lost, failed)))
        // Without a list from before, every copied pack must be read.
        assertFalse(packsStillRead(null, listOf(ready, failed)))
        assertTrue(packsStillRead(null, listOf(ready)))
    }
}
