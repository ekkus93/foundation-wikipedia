package org.foundationlibrary.reader

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.wiki_ffi.LibraryPack
import uniffi.wiki_ffi.PackCondition
import uniffi.wiki_ffi.PackKind
import uniffi.wiki_ffi.PackReview
import uniffi.wiki_ffi.PackTrust

/** REM-021.6: which installs of a folder are updates. */
class PackReplacementTest {
    private fun installed(trust: PackTrust = PackTrust.VERIFIED_PUBLISHER) = LibraryPack(
        digest = "old", packId = "a", kind = PackKind.ARTICLES, project = "enwiki",
        snapshot = "20261001", lineage = "enwiki/a", version = 2u, trust = trust,
        trustLabel = "", articles = 1u, images = 0u, bytes = 1u, missingVolumes = emptyList(),
        volumes = emptyList(), textInstalled = true, imagesComplete = true,
        repairActions = emptyList(), available = true, condition = PackCondition.READY,
    )

    private fun review(
        version: ULong = 3u,
        lineage: String = "enwiki/a",
        trust: PackTrust = PackTrust.VERIFIED_PUBLISHER,
    ) = PackReview(
        digest = "new", packId = "a", kind = PackKind.ARTICLES, project = "enwiki",
        lineage = lineage, version = version, trust = trust, trustLabel = "", articles = 1u,
        images = 0u, declaredBytes = 1u, licenseNotice = "", restores = false,
    )

    @Test
    fun aNewerOfficialVersionOfAnInstalledPackIsAnUpdate() {
        assertTrue(replacesInstalled(review(), listOf(installed())))
    }

    @Test
    fun anotherPackIsNot() {
        assertFalse(replacesInstalled(review(lineage = "enwiki/b"), listOf(installed())))
        assertFalse(replacesInstalled(review(version = 2u), listOf(installed())))
        assertFalse(replacesInstalled(review(), emptyList()))
    }

    @Test
    fun aCustomPackReplacesNothingAndIsNotReplaced() {
        val custom = PackTrust.CUSTOM_INTEGRITY_VERIFIED
        assertFalse(replacesInstalled(review(trust = custom), listOf(installed(custom))))
        assertFalse(replacesInstalled(review(), listOf(installed(custom))))
    }
}
