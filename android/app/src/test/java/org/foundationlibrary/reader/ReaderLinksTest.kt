package org.foundationlibrary.reader

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class ReaderLinksTest {
    private val current = "https://foundation.invalid/wiki/Moon"

    @Test
    fun articleLinksResolveToTitlesWithFragments() {
        assertEquals(
            ReaderLink.Article("Isaac Newton", null),
            ReaderLinks.classify("https://foundation.invalid/wiki/Isaac_Newton", current),
        )
        assertEquals(
            ReaderLink.Article("General relativity", "History"),
            ReaderLinks.classify("https://foundation.invalid/wiki/General_relativity#History", current),
        )
        assertEquals(
            ReaderLink.Article("AC/DC", null),
            ReaderLinks.classify("https://foundation.invalid/wiki/AC/DC", current),
        )
        assertEquals(
            ReaderLink.Article("Éclair", null),
            ReaderLinks.classify("https://foundation.invalid/wiki/%C3%89clair", current),
        )
    }

    @Test
    fun anchorsInTheCurrentDocumentStayInPage() {
        assertEquals(
            ReaderLink.InPage("cite_note-1"),
            ReaderLinks.classify("https://foundation.invalid/wiki/Moon#cite_note-1", current),
        )
        assertEquals(ReaderLink.Blocked, ReaderLinks.classify(current, current))
    }

    @Test
    fun outsideLinksAreExternalAndEverythingElseIsBlocked() {
        assertEquals(
            ReaderLink.External("https://example.org/a?b=c"),
            ReaderLinks.classify("https://example.org/a?b=c", current),
        )
        for (blocked in listOf(
            "javascript:alert(1)",
            "file:///data/data/org.foundationlibrary.reader/x",
            "content://x/y",
            "intent://x#Intent;end",
            "http://foundation.invalid/wiki/Moon",
            "https://foundation.invalid:8443/wiki/Moon",
            "https://foundation.invalid/w/index.php?title=Moon",
            "https://foundation.invalid/wiki/Moon?action=raw",
            "https://foundation.invalid/wiki/",
            "https://user@example.org/",
            "not a url",
            // SEC-001: bidi overrides and control characters disguise links.
            "https://example.org/\u202Egnp.exe",
            "https://exam\u2066ple.org/",
            "https://example.org/a\u0000b",
            "https://example.org/" + "a".repeat(9000),
            // SEC-001: nothing on this phone or its local network.
            "http://192.168.1.1/admin",
            "https://10.0.0.5:8443/x",
            "http://127.0.0.1/",
            "http://2130706433/",
            "http://0x7f.0x0.0x0.0x1/",
            "http://[::1]/",
            "https://[fe80::1]:80/",
            "http://localhost:8080/",
            "http://printer.local/",
            "https://router.lan/",
            "http://nas.home.arpa/",
            "http://app.localhost/",
            "http://intranet.internal/",
        )) {
            assertEquals(blocked, ReaderLink.Blocked, ReaderLinks.classify(blocked, current))
        }
    }

    @Test
    fun onlyExactPackImageRequestsAreRecognised() {
        val digest = "ab".repeat(32)
        assertEquals(digest, ReaderLinks.imageDigest("https://foundation.invalid/media/$digest", false))
        assertEquals(null, ReaderLinks.imageDigest("https://foundation.invalid/media/$digest", true))
        for (other in listOf(
            "https://foundation.invalid/media/${"AB".repeat(32)}",
            "https://foundation.invalid/media/$digest?x=1",
            "https://foundation.invalid/media/$digest#x",
            "https://foundation.invalid/media/${digest}0",
            "https://foundation.invalid/media/../wiki/Moon",
            "https://foundation.invalid/wiki/$digest",
            "http://foundation.invalid/media/$digest",
            "https://foundation.invalid:444/media/$digest",
            "https://evil.example/media/$digest",
            "https://user@foundation.invalid/media/$digest",
            "not a url",
        )) {
            assertEquals(other, null, ReaderLinks.imageDigest(other, false))
        }
    }

    @Test
    fun onlyTheCurrentDocumentIsServed() {
        val doc = "https://foundation.invalid/wiki/%C3%89clair"
        assertTrue(ReaderLinks.isDocumentRequest(doc, true, doc))
        assertTrue(ReaderLinks.isDocumentRequest("https://foundation.invalid/wiki/Éclair", true, doc))
        assertFalse(ReaderLinks.isDocumentRequest(doc, false, doc))
        assertFalse(ReaderLinks.isDocumentRequest(doc, true, null))
        for (other in listOf(
            "https://foundation.invalid/wiki/Moon",
            "https://foundation.invalid/wiki/%C3%89clair?x=1",
            "http://foundation.invalid/wiki/%C3%89clair",
            "https://foundation.invalid:444/wiki/%C3%89clair",
            "https://example.org/wiki/%C3%89clair",
            "https://foundation.invalid/favicon.ico",
        )) {
            assertFalse(other, ReaderLinks.isDocumentRequest(other, true, doc))
        }
    }

    @Test
    fun theBackStackIsBoundedDeduplicatedAndRestorable() {
        val moon = ReaderEntry("enwiki", 1, "Moon")
        val tide = ReaderEntry("enwiki", 2, "Tide")
        var nav = ReaderNavigation().open(moon).open(moon).open(tide)
        assertEquals(listOf(moon, tide), nav.entries)
        assertTrue(nav.canGoBack)
        nav = nav.back()
        assertEquals(moon, nav.current)
        assertFalse(nav.canGoBack)
        assertEquals(nav, nav.back())

        var long = ReaderNavigation()
        for (id in 1L..80L) long = long.open(ReaderEntry("enwiki", id, "A$id"))
        assertEquals(ReaderNavigation.MAX_DEPTH, long.entries.size)
        assertEquals(80L, long.current?.pageId)

        // The same page online and from a pack are different entries, and
        // each keeps its source through saved state (MOB-002).
        val liveMoon = ReaderEntry("enwiki", 1, "Moon", online = true)
        val mixed = ReaderNavigation().open(moon).open(liveMoon).open(tide)
        assertEquals(listOf(moon, liveMoon, tide), mixed.entries)
        val restored = ReaderNavigation.restore(mixed.save())
        assertEquals(listOf(moon, liveMoon, tide), restored.entries)
        assertNull(ReaderNavigation.restore(listOf("enwiki", "1", "Moon", "elsewhere")).current)
        assertNull(ReaderNavigation.restore(listOf("enwiki", "1", "Moon")).current)
        assertNull(ReaderNavigation.restore(listOf("enwiki", "x", "Moon", "pack")).current)
        assertNull(ReaderNavigation.restore(listOf("enwiki", "1")).current)
        assertNull(ReaderNavigation.restore(listOf("enwiki", "-1", "Moon", "pack")).current)
        assertNull(ReaderNavigation.restore(null).current)
    }

    @Test
    fun theViewerPageShowsOneExactPackImageAndCanLoadNothingElse() {
        val digest = "ab".repeat(32)
        val url = ReaderLinks.viewerUrl(digest)
        assertEquals("https://foundation.invalid/viewer/$digest", url)
        // The page is served as a main-frame document, never as an image.
        assertTrue(ReaderLinks.isDocumentRequest(url, true, url))
        assertNull(ReaderLinks.imageDigest(url, false))
        run {
            val page = ReaderLinks.viewerDocument(digest)
            assertTrue(page.contains("<img src=\"https://foundation.invalid/media/$digest\" alt=\"Image\">"))
            assertTrue(page.contains("default-src 'none'; img-src https://foundation.invalid; style-src 'unsafe-inline'"))
            assertEquals(1, Regex("<img\\b").findAll(page).count())
            assertFalse(page.contains("<script"))
            assertFalse(page.contains("<a "))
        }
        // Anything that is not a SHA-256 could break out of the attribute.
        for (bad in listOf("", "abc", "AB".repeat(32), "\"><script>".padEnd(64, 'a'))) {
            assertThrows(IllegalArgumentException::class.java) {
                ReaderLinks.viewerDocument(bad)
            }
        }
    }

    @Test
    fun aLivePageMayLoadImagesOnlyFromWikimediaMediaHosts() {
        for (url in listOf(
            "https://upload.wikimedia.org/wikipedia/commons/thumb/e/e1/Moon.jpg/250px-Moon.jpg",
            "https://wikimedia.org/api/rest_v1/media/math/render/svg/abc123",
        )) {
            assertTrue(url, ReaderLinks.onlineImageAllowed(url, mainFrame = false))
            assertFalse(url, ReaderLinks.onlineImageAllowed(url, mainFrame = true))
        }
        for (url in listOf(
            "http://upload.wikimedia.org/x.png",
            "https://upload.wikimedia.org.evil.example/x.png",
            "https://upload.wikimedia.org:8443/x.png",
            "https://en.wikipedia.org/w/index.php?title=Special:Random",
            "https://wikimedia.org/api/rest_v1/page/html/Moon",
            "https://maps.wikimedia.org/img/osm-intl,8,35,139,300x200.png",
            "https://upload.wikimedia.org/x y.png",
            "https://evil.example/https://upload.wikimedia.org/x.png",
        )) {
            assertFalse(url, ReaderLinks.onlineImageAllowed(url, mainFrame = false))
        }
    }

    @Test
    fun aSavedPageOpensFromThePackFirstThenLiveThenNowhere() {
        assertEquals(ReaderEntry("enwiki", 1, "Moon"), savedPageEntry("enwiki", 1, "Moon", "Moon"))
        assertEquals(ReaderEntry("enwiki", 1, "Moon", online = true), savedPageEntry("enwiki", 1, null, "Moon"))
        assertNull(savedPageEntry("enwiki", 1, null, null))
        // Only a live page's title is stored with it.
        assertEquals("Moon", ShownPage("enwiki", 1, 7, "Moon", online = true).liveTitle)
        assertNull(ShownPage("enwiki", 1, 7, "Moon", online = false).liveTitle)
    }

    @Test
    fun anOfflineResultSaysWhichPackItIsIn() {
        assertEquals("In enwiki-maths-12", offlineResultSource("enwiki-maths-12"))
        assertEquals("Saved article", offlineResultSource(""))
    }
}
