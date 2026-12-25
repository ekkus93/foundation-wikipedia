package org.foundationlibrary.reader

import android.app.Application
import android.content.Context
import androidx.compose.runtime.mutableStateOf
import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import uniffi.wiki_ffi.UnavailableImage
import uniffi.wiki_ffi.VolumeDependency
import uniffi.wiki_ffi.VolumeStatus

/** The images notice: how long its dismissal and its open list last. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class ImageNoticeTest {
    private val preferences
        get() = ApplicationProvider.getApplicationContext<Application>()
            .getSharedPreferences("notice-test", Context.MODE_PRIVATE)

    private val document = "<html><head></head><body><main></main></body></html>"

    private fun lacking(vararg volumes: String) = volumes.map {
        UnavailableImage("", "d", VolumeDependency(it, VolumeStatus.NOT_INSTALLED))
    }

    /** A new one is what a restarted app makes. */
    private fun state(open: String? = null) = ImageNoticeState(preferences, mutableStateOf(open))

    private fun ImageNoticeState.shows(unavailable: List<UnavailableImage>, pageId: ULong = 1u) =
        "<aside" in page("enwiki", pageId, document, unavailable, emptyList())

    @Before
    fun nothingIsStored() {
        preferences.edit().clear().commit()
    }

    @Test
    fun aDismissedNoticeStaysAwayAfterARestart() {
        state().dismiss("enwiki", 1u, lacking("b", "a"))
        val restarted = state()
        // The same volumes in any order, on this article only.
        assertFalse(restarted.shows(lacking("a", "b")))
        assertTrue(restarted.shows(lacking("a", "b"), pageId = 2u))
    }

    @Test
    fun aChangeInTheMissingVolumesBringsItBackForGood() {
        state().dismiss("enwiki", 1u, lacking("a", "b"))
        val restarted = state()
        assertTrue(restarted.shows(lacking("a")))
        restarted.shown("enwiki", 1u, lacking("a"))
        // Lacking both again is a new change, not the old dismissal.
        assertTrue(state().shows(lacking("a", "b")))
    }

    @Test
    fun theRecordHoldsOnlyTheNewestArticles() {
        var record: String? = null
        for (page in 1..DismissedNotices.MAX + 5) {
            record = DismissedNotices.dismiss(record, "enwiki:$page", "a")
        }
        assertEquals(DismissedNotices.MAX, record!!.lines().size)
        assertFalse(DismissedNotices.isDismissed(record, "enwiki:5", "a"))
        assertTrue(DismissedNotices.isDismissed(record, "enwiki:6", "a"))
        assertNull(DismissedNotices.forgetIfChanged(record, "enwiki:6", "a"))
    }

    /** The open list outlives a reload of the same page, not another page. */
    @Test
    fun anOpenVolumeListLastsWhileItsPageIsShown() {
        val open = mutableStateOf<String?>(null)
        val first = ImageNoticeState(preferences, open)
        first.toggleVolumes("enwiki", 1u)
        // What a configuration change restores is the saved value.
        val recreated = state(open.value)
        recreated.shown("enwiki", 1u, lacking("a"))
        val page = recreated.page("enwiki", 1u, document, lacking("a"), emptyList())
        assertTrue(page, "aria-expanded=\"true\">Hide volumes</a><ul><li>a</li></ul>" in page)
        recreated.shown("enwiki", 2u, lacking("a"))
        recreated.shown("enwiki", 1u, lacking("a"))
        val again = recreated.page("enwiki", 1u, document, lacking("a"), emptyList())
        assertTrue(again, "aria-expanded=\"false\">Show volumes</a>" in again)
        assertFalse(again, "<ul>" in again)
    }
}
