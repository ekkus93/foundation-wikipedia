package org.foundationlibrary.reader

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import uniffi.wiki_ffi.LibraryPack
import uniffi.wiki_ffi.PackCondition
import uniffi.wiki_ffi.PackKind
import uniffi.wiki_ffi.PackTrust
import uniffi.wiki_ffi.VolumeDependency
import uniffi.wiki_ffi.VolumeStatus

class PackOfArticleTest {
    private fun pack(digest: String, vararg volumes: String, kind: PackKind = PackKind.ARTICLES) =
        LibraryPack(
            digest = digest, packId = digest, kind = kind, project = "enwiki",
            snapshot = "20261101", lineage = "enwiki/$digest", version = 1u,
            trust = PackTrust.CUSTOM_INTEGRITY_VERIFIED, trustLabel = "", articles = 1u,
            images = 0u, bytes = 1u, missingVolumes = volumes.toList(),
            volumes = volumes.map { VolumeDependency(it, VolumeStatus.NOT_INSTALLED) },
            textInstalled = true, imagesComplete = volumes.isEmpty(),
            repairActions = emptyList(), available = true, condition = PackCondition.READY,
        )

    private val packs = listOf(
        pack("a", "v1"),
        pack("b", "v1", "v2"),
        pack("images", kind = PackKind.IMAGES),
    )

    @Test
    fun theSearchHitsPackIsTaken() {
        assertEquals("a", packHolding(packs, "a", setOf("v1")))
    }

    @Test
    fun withoutOneTheOnlyPackUsingEveryMissingVolumeIs() {
        assertEquals("b", packHolding(packs, null, setOf("v2")))
        assertEquals("b", packHolding(packs, "images", setOf("v1", "v2")))
    }

    @Test
    fun noPackIsGuessed() {
        assertNull("two use it", packHolding(packs, null, setOf("v1")))
        assertNull("none uses it", packHolding(packs, null, setOf("v3")))
        assertNull("nothing missing", packHolding(packs, null, emptySet()))
    }
}
