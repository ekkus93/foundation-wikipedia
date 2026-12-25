package org.foundationlibrary.reader

import android.app.Application
import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** What the welcome page says in each state of the reader. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class WelcomeTextTest {
    private val resources get() = ApplicationProvider.getApplicationContext<Application>().resources

    private fun text(online: Boolean, workingOffline: Boolean, packs: Int?, articles: Long = 0) =
        welcomeText(resources, online, workingOffline, packs?.let { InstalledArticles(it, articles) })

    private fun WelcomeText.all() = paragraphs.joinToString(" ")

    @Test
    fun searchingPacksSaysWhatIsSearchedAndHowToGoOnline() {
        val shown = text(online = false, workingOffline = false, packs = 6, articles = 29_730)
        assertEquals(
            "Search above to look through your 6 offline article packs (29,730 articles). " +
                "To read live Wikipedia instead, choose Wikipedia with the source button by the search field.",
            shown.all(),
        )
        assertNull(shown.packsLink)
        assertTrue(text(false, false, 1, 500).all().startsWith("Search above to look through your offline article pack (500 articles)."))
    }

    @Test
    fun withNoPacksItSaysHowToInstallThemAndLinksThere() {
        val shown = text(online = false, workingOffline = false, packs = 0)
        assertTrue(shown.all(), "Settings › Wikipedia & Offline Data" in shown.all())
        assertTrue(shown.all(), "choose Wikipedia" in shown.all())
        assertEquals("Open Wikipedia & Offline Data", shown.packsLink)
    }

    @Test
    fun onlineSaysWhereArticlesComeFrom() {
        val none = text(online = true, workingOffline = false, packs = 0).all()
        assertTrue(none, none.startsWith("Search above to read Wikipedia online, or switch to your offline packs."))
        assertTrue(none, "Install packs in" in none)
        val some = text(online = true, workingOffline = false, packs = 6).all()
        assertTrue(some, "Your 6 offline packs can be read without a connection." in some)
        assertFalse(some, "Install packs" in some)
    }

    @Test
    fun workingOfflineNeverOffersToReadOnline() {
        for (packs in listOf(null, 0, 3)) {
            val shown = text(online = false, workingOffline = true, packs = packs)
            assertTrue(shown.all(), "Work offline is on" in shown.all())
            assertFalse(shown.all(), "Wikipedia online" in shown.all())
            assertFalse(shown.all(), "choose Wikipedia" in shown.all())
            assertFalse(shown.all(), "live Wikipedia" in shown.all())
        }
    }

    @Test
    fun thePageIsScriptFreeAndEscaped() {
        val page = welcomeHtml(dark = true, WelcomeText(listOf("a < b"), packsLink = "Packs & data"))
        assertTrue(page, "<html lang=\"en\" class=\"dark\">" in page)
        assertTrue(page, "<p>a &lt; b</p>" in page)
        assertTrue(page, "<a href=\"$MANAGE_PACKS_URL\">Packs &amp; data</a>" in page)
        assertFalse(page, "<script" in page)
    }
}
