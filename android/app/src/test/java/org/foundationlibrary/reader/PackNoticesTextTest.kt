package org.foundationlibrary.reader

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import uniffi.wiki_ffi.PackCredit

class PackNoticesTextTest {
    @Test
    fun aCreditsMakerAndLicenceReadLikeTheDesktop() {
        assertEquals(
            "Ann · CC0",
            creditByline(PackCredit("Red_square.png", "Ann", "CC0", "https://commons.example/File:Red.png", "")),
        )
    }

    @Test
    fun missingFieldsAreSaidPlainly() {
        assertEquals("Creator not stated · licence not stated", creditByline(PackCredit("", "", "", "", "")))
    }

    /** Only a web address is offered as a link; anything else is shown whole. */
    @Test
    fun onlyAWebAddressIsALink() {
        assertEquals("commons.wikimedia.org", linkHost("https://commons.wikimedia.org/wiki/File:A.png"))
        assertEquals("commons.wikimedia.org", linkHost("https://commons.wikimedia.org/wiki/File:A|B.png"))
        assertNull(linkHost("File:A.png"))
        assertNull(linkHost("javascript:alert(1)"))
        assertNull(linkHost("intent://x#Intent;end"))
    }
}
