package org.foundationlibrary.reader

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.wiki_ffi.OmissionCategory
import uniffi.wiki_ffi.OmittedImage
import uniffi.wiki_ffi.RepairAction
import uniffi.wiki_ffi.RepairKind
import uniffi.wiki_ffi.UnavailableImage
import uniffi.wiki_ffi.VolumeDependency
import uniffi.wiki_ffi.VolumeStatus

class ImageAvailabilityTextTest {
    private fun vol(status: VolumeStatus, lineage: String = "enwiki/images/biology/02") =
        VolumeDependency(lineage, status)

    @Test
    fun eachStatusHasItsOwnWordingAndPresentHasNone() {
        assertNull(ImageAvailabilityText.volumeLine(vol(VolumeStatus.PRESENT)))
        val lines = listOf(
            VolumeStatus.NOT_INSTALLED, VolumeStatus.FILE_MISSING, VolumeStatus.DAMAGED,
            VolumeStatus.FAILED_VERIFICATION, VolumeStatus.OTHER_SOURCE,
        ).map { ImageAvailabilityText.volumeLine(vol(it))!! }
        assertEquals(lines.size, lines.toSet().size)
        assertTrue(lines.all { "enwiki/images/biology/02" in it })
        assertTrue("is not installed" in lines[0])
        assertTrue("file is missing" in lines[1])
        assertTrue("file is damaged" in lines[2])
        assertTrue("failed verification" in lines[3])
        assertEquals(
            "Image volume enwiki/images/biology/02 is present, but from another source; it is not used.",
            lines[4],
        )
    }

    @Test
    fun volumeLinesSkipPresentVolumes() {
        val lines = ImageAvailabilityText.volumeLines(
            listOf(vol(VolumeStatus.PRESENT, "a/1"), vol(VolumeStatus.DAMAGED, "a/2")),
        )
        assertEquals(1, lines.size)
        assertTrue("a/2" in lines.single())
    }

    @Test
    fun anIncompletePackIsNeverCalledComplete() {
        assertEquals("Text and images installed.", ImageAvailabilityText.summary(true, true))
        val incomplete = ImageAvailabilityText.summary(true, false)!!
        assertTrue("incomplete" in incomplete)
        assertFalse("images installed" in incomplete.lowercase())
        assertNull(ImageAvailabilityText.summary(false, false))
        assertNull(ImageAvailabilityText.summary(false, true))
    }

    @Test
    fun actionsAreNamedAndOnlyFileActionsUseThePicker() {
        val labels = RepairKind.values().map {
            ImageAvailabilityText.actionLabel(RepairAction(it, "x/1"))
        }
        assertEquals(3, labels.toSet().size)
        assertTrue(ImageAvailabilityText.usesFilePicker(RepairKind.IMPORT_VOLUME_FILE))
        assertTrue(ImageAvailabilityText.usesFilePicker(RepairKind.RESTORE_VOLUME_FILE))
        assertFalse(ImageAvailabilityText.usesFilePicker(RepairKind.DOWNLOAD_OFFICIAL_VOLUME))
    }

    @Test
    fun articleBannerNamesEachVolumeOnceAndCountsImages() {
        assertNull(ImageAvailabilityText.articleBanner(emptyList()))
        val missing = vol(VolumeStatus.NOT_INSTALLED, "a/1")
        val banner = ImageAvailabilityText.articleBanner(
            listOf(
                UnavailableImage("A.png", "aa", missing),
                UnavailableImage("B.png", "bb", missing),
                UnavailableImage("C.png", "cc", vol(VolumeStatus.DAMAGED, "a/2")),
            ),
        )!!
        assertEquals(
            "3 images in this article are not available offline: 2 image volumes are unavailable.",
            banner.headline,
        )
        assertEquals(2, banner.volumeLines.size)
        assertEquals(
            "1 image in this article is not available offline: 1 image volume is not installed.",
            ImageAvailabilityText.articleBanner(listOf(UnavailableImage("A.png", "aa", missing)))!!.headline,
        )
    }

    @Test
    fun anImageWithNoKnownVolumeStillGetsAnExplanation() {
        val banner = ImageAvailabilityText.articleBanner(listOf(UnavailableImage("", "aa", null)))!!
        assertEquals(
            "1 image in this article is not available offline: its image volume is not installed.",
            banner.headline,
        )
        assertEquals(emptyList<String>(), banner.volumeLines)
    }

    @Test
    fun volumesThatAreAllNotInstalledAreCountedAsSuch() {
        val images = (1..12).map {
            UnavailableImage("$it.png", "$it", vol(VolumeStatus.NOT_INSTALLED, "a/${it % 6}"))
        }
        assertEquals(
            "12 images in this article are not available offline: 6 image volumes are not installed.",
            ImageAvailabilityText.articleBanner(images)!!.headline,
        )
    }

    @Test
    fun theDisabledDownloadHintNamesTheCatalogAndTheImportFallback() {
        assertEquals(
            "Refresh the official catalog to download missing volumes, or import their files.",
            ImageAvailabilityText.REFRESH_CATALOG_HINT,
        )
    }

    @Test
    fun aVolumeDownloadAskedForWhileBusyIsAnsweredNotDropped() {
        assertEquals(
            "Another download is running. Download this volume when it finishes.",
            ImageAvailabilityText.VOLUME_DOWNLOAD_BUSY_MESSAGE,
        )
    }

    @Test
    fun omissionsAreSummarisedByCategoryLabelAndNothingIsNull() {
        assertEquals(null, ImageAvailabilityText.omittedLine(emptyList()))
        val left = { file: String, category: OmissionCategory, label: String ->
            OmittedImage(file, category, "note", label)
        }
        assertEquals(
            "Left out of this pack: too large to pack (1), map not drawn (2).",
            ImageAvailabilityText.omittedLine(
                listOf(
                    left("File:A.jpg", OmissionCategory.TOO_LARGE, "too large to pack"),
                    left("map:0", OmissionCategory.MAP_NOT_DRAWN, "map not drawn"),
                    left("map:1", OmissionCategory.MAP_NOT_DRAWN, "map not drawn"),
                ),
            ),
        )
    }

    @Test
    fun severalAbsentVolumesBecomeOneLineWithTheCount() {
        fun volume(name: String, status: VolumeStatus) = VolumeDependency(name, status)
        val missing = List(9) { volume("enwiki/images/$it", VolumeStatus.NOT_INSTALLED) }
        assertEquals(
            "Text installed. 9 image volumes are not installed.",
            ImageAvailabilityText.volumesSummary(true, missing),
        )
        assertEquals(
            "2 image volumes are not available.",
            ImageAvailabilityText.volumesSummary(
                false,
                listOf(volume("a", VolumeStatus.DAMAGED), volume("b", VolumeStatus.NOT_INSTALLED)),
            ),
        )
        assertNull(ImageAvailabilityText.volumesSummary(true, missing.take(1)))
        assertNull(
            ImageAvailabilityText.volumesSummary(
                true,
                listOf(volume("a", VolumeStatus.PRESENT), volume("b", VolumeStatus.DAMAGED)),
            ),
        )
    }
}
