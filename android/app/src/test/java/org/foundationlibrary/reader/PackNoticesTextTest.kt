package org.foundationlibrary.reader

import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.wiki_ffi.PackCredit

class PackNoticesTextTest {
    @Test
    fun aCreditReadsLikeTheDesktop() {
        assertEquals(
            "Red_square.png: Ann · CC0 · Source: https://commons.example/File:Red.png " +
                "Converted to WebP without loss of quality.",
            creditText(
                PackCredit(
                    "Red_square.png", "Ann", "CC0", "https://commons.example/File:Red.png",
                    "Converted to WebP without loss of quality.",
                ),
            ),
        )
    }

    @Test
    fun missingFieldsAreSaidPlainly() {
        assertEquals("Creator not stated · licence not stated", creditText(PackCredit("", "", "", "", "")))
    }
}
