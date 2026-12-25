package org.foundationlibrary.reader

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.wiki_ffi.LibraryPack
import uniffi.wiki_ffi.OfficialCatalogInfo
import uniffi.wiki_ffi.OfficialPackInfo
import uniffi.wiki_ffi.PackCondition
import uniffi.wiki_ffi.PackKind
import uniffi.wiki_ffi.PackTrust

private const val MB = 1L shl 20
private const val GB = 1L shl 30

/** A catalog entry of pack [id]; version 3 updating 2 unless said otherwise. */
internal fun offered(
    id: String,
    bytes: Long = 100 * MB,
    images: Long = 0,
    partial: Long = 0,
    version: ULong = 3u,
    updates: ULong? = 2u,
    installed: Boolean = false,
    kind: PackKind = PackKind.ARTICLES,
) = OfficialPackInfo(
    packId = id, kind = kind, project = "enwiki", snapshot = "20261101",
    lineage = "enwiki/$id", version = version, title = "Title $id", bytes = bytes.toULong(),
    downloadBytes = (bytes + images).toULong(), downloadedBytes = partial.toULong(),
    requiredFreeBytes = (bytes + images - partial).toULong(), installed = installed,
    updatesVersion = updates,
)

internal fun catalogOf(vararg packs: OfficialPackInfo) =
    OfficialCatalogInfo("Project", 2u, "20261224", packs.toList())

private fun installedPack(id: String, trust: PackTrust = PackTrust.VERIFIED_PUBLISHER) = LibraryPack(
    digest = id, packId = id, kind = PackKind.ARTICLES, project = "enwiki", snapshot = "20261001",
    lineage = "enwiki/$id", version = 2u, trust = trust, trustLabel = "", articles = 1u,
    images = 0u, bytes = 1u, missingVolumes = emptyList(), volumes = emptyList(),
    textInstalled = true, imagesComplete = true, repairActions = emptyList(), available = true,
    condition = PackCondition.READY,
)

/** What the one review of an Update all includes and says. */
class UpdateAllPlanTest {
    private fun plan(
        catalog: OfficialCatalogInfo,
        installed: List<LibraryPack> = catalog.packs.map { installedPack(it.packId) },
        free: Long = 100 * GB,
    ) = planUpdateAll(catalog, installed, free, mobileData = false)

    @Test
    fun onlyArticlePacksWithAnUpdateAreIncluded() {
        val plan = plan(
            catalogOf(
                offered("a"),
                offered("new", updates = null),
                offered("done", installed = true),
                offered("volume", kind = PackKind.IMAGES),
                offered("b"),
            ),
        )
        assertEquals(listOf("a", "b"), plan.items.map { it.packId })
        assertEquals(2uL, plan.items.first().previousVersion)
        assertEquals(3uL, plan.items.first().version)
    }

    @Test
    fun totalsCountImagesAndWhatIsAlreadyDownloaded() {
        val plan = plan(
            catalogOf(offered("a", images = 50 * MB), offered("b", partial = 40 * MB)),
        )
        assertEquals(210 * MB, plan.downloadBytes)
        // The download, 256 MiB for the batch and 32 MiB for each of its packs.
        assertEquals(210 * MB + 320 * MB, plan.extraBytes)
        assertEquals(1, plan.withImages)
        assertFalse(plan.mayNotFit)
        assertFalse(plan.nothingFits)
    }

    /**
     * The host measurement the allowance comes from (REM-021.6): updating 49
     * packs, the database and its log peaked 858 MB above where they started.
     */
    @Test
    fun theIndexAllowanceIsAtLeastTwiceWhatTheFullUpdateWasMeasuredToNeed() {
        val catalog = catalogOf(*Array(49) { offered("p$it") })
        val allowed = plan(catalog).extraBytes - plan(catalog).downloadBytes
        assertTrue("only $allowed bytes", allowed >= 2 * 858_000_000L)
        assertEquals((256 + 49 * 32) * MB, allowed)
    }

    @Test
    fun spaceIsWarnedAboutAndRefusedOnlyWhenNothingFits() {
        val catalog = catalogOf(offered("a", bytes = 2 * GB), offered("b", bytes = 2 * GB))
        val tight = plan(catalog, free = 3 * GB + MB)
        assertTrue(tight.mayNotFit)
        assertFalse(tight.nothingFits)
        assertTrue(plan(catalog, free = 2 * GB).nothingFits)
    }

    @Test
    fun aPackWhoseInstalledCopyDiffersIsLeftOutByName() {
        val catalog = catalogOf(offered("a"), offered("b"))
        val plan = plan(
            catalog,
            installed = listOf(
                installedPack("a"),
                installedPack("b", PackTrust.CUSTOM_INTEGRITY_VERIFIED),
            ),
        )
        assertEquals(listOf("a"), plan.items.map { it.packId })
        assertEquals(listOf("Title b"), plan.leftOut)
    }

    @Test
    fun anItemSurvivesBeingSaved() {
        val item = plan(catalogOf(offered("a"))).items.single().copy(failed = true)
        assertEquals(item, PackUpdateItem.decode(item.encode()))
        assertEquals(null, PackUpdateItem.decode("a.wpack"))
    }

    @Test
    fun theLicenceIsComparedByRustsWording() {
        val notice = "Article text: CC BY-SA 4.0. No images. Credits are shown at the end of every article."
        assertTrue(sameTextLicence("CC BY-SA 4.0", notice))
        assertFalse(sameTextLicence("CC BY-SA 3.0", notice))
        assertFalse(sameTextLicence("CC BY 4.0", notice))
        assertTrue(
            sameTextLicence(
                "the licence the pack names as MIT",
                "Article text: licence named MIT by this pack. No images.",
            ),
        )
        assertTrue(
            sameTextLicence(
                "a licence this pack does not state",
                "Article text: no licence stated by this pack.",
            ),
        )
        assertFalse(sameTextLicence("CC BY-SA 4.0", "Text licence: CC BY-SA 4.0."))
    }
}
