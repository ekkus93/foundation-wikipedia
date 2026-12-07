package org.foundationlibrary.reader

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PackFolderImportTest {
    @Test
    fun onlyPackFilesAreTakenInTheOrderAPersonReadsThem() {
        val names = listOf(
            "enwiki-maths-10.wpack",
            "SHA256SUMS",
            "enwiki-maths-2.wpack",
            "enwiki-maths-01.wpack",
            ".trashed-enwiki-maths-03.wpack",
            "notes.txt",
            "Physics-1.WPACK",
            "enwiki-maths-2.wpack",
            "enwiki-maths-69.wpack",
        )
        assertEquals(
            listOf(
                "enwiki-maths-01.wpack",
                "enwiki-maths-2.wpack",
                "enwiki-maths-10.wpack",
                "enwiki-maths-69.wpack",
                "Physics-1.WPACK",
            ),
            packFileNames(names),
        )
        val padded = (1..69).map { "enwiki-maths-%02d.wpack".format(it) }
        assertEquals(padded, packFileNames(padded.shuffled(java.util.Random(7))))
    }

    @Test
    fun theSummaryCountsEachOutcomeAndNamesEachFailure() {
        val results = listOf(
            "a.wpack" to FolderImportOutcome.Installed("a"),
            "b.wpack" to FolderImportOutcome.AlreadyInstalled,
            "c.wpack" to FolderImportOutcome.Failed("This pack failed verification."),
            "d.wpack" to FolderImportOutcome.Installed("d"),
        )
        assertEquals(
            "Installed 2 packs.\n1 was already installed.\n1 could not be installed:\n" +
                "c.wpack: This pack failed verification.\nTheir articles are now in offline search.",
            folderImportSummary(results, total = 4),
        )
    }

    @Test
    fun aStoppedImportSaysHowManyWereNotTried() {
        val one = listOf("a.wpack" to FolderImportOutcome.Installed("a"))
        val text = folderImportSummary(one, total = 69)
        assertTrue(text, text.startsWith("Installed 1 pack."))
        assertTrue(text, text.contains("Stopped; 68 packs were not tried."))
        val none = folderImportSummary(emptyList(), total = 1)
        assertEquals("No packs were installed.\nStopped; 1 pack was not tried.", none)
        assertFalse(none.contains("offline search"))
    }
}
