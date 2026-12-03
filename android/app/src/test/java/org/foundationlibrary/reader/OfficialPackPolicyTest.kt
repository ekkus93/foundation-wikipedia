package org.foundationlibrary.reader

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class OfficialPackPolicyTest {
    private fun gate(
        disclosure: Boolean = true,
        offline: Boolean = false,
        network: DownloadNetwork = DownloadNetwork.UNMETERED,
        mobile: Boolean = false,
        needed: Long? = null,
        available: Long? = null,
    ) = officialDownloadGate(disclosure, offline, network, mobile, needed, available)

    @Test
    fun theDisclosureComesBeforeAnythingElse() {
        assertEquals(
            DownloadGate.NeedsDisclosure,
            gate(disclosure = false, offline = true, network = DownloadNetwork.NONE),
        )
    }

    @Test
    fun offlineModeAndMissingNetworkBlock() {
        assertEquals(DownloadGate.WorkingOffline, gate(offline = true))
        assertEquals(DownloadGate.NoNetwork, gate(network = DownloadNetwork.NONE))
    }

    @Test
    fun mobileDataNeedsExplicitPermission() {
        assertEquals(DownloadGate.WifiOnly, gate(network = DownloadNetwork.METERED))
        assertEquals(DownloadGate.Allowed, gate(network = DownloadNetwork.METERED, mobile = true))
        assertEquals(DownloadGate.Allowed, gate(network = DownloadNetwork.UNMETERED))
    }

    @Test
    fun freeSpaceIsCheckedAgainstTheEstimate() {
        assertEquals(
            DownloadGate.NotEnoughSpace(2_000, 1_999),
            gate(needed = 2_000, available = 1_999),
        )
        assertEquals(DownloadGate.Allowed, gate(needed = 2_000, available = 2_000))
        val message = downloadGateMessage(gate(needed = 3L shl 30, available = 1L shl 30))!!
        assertTrue(message, message.contains("3.0 GB") && message.contains("1.0 GB"))
    }

    @Test
    fun preferencesDefaultToOff() {
        assertFalse(OfficialPackPreference.disclosureAccepted(null))
        assertFalse(OfficialPackPreference.mobileDataAllowed(null))
        assertTrue(OfficialPackPreference.disclosureAccepted(OfficialPackPreference.encodeDisclosure()))
        assertTrue(
            OfficialPackPreference.mobileDataAllowed(OfficialPackPreference.encodeMobileData(true)),
        )
        assertFalse(
            OfficialPackPreference.mobileDataAllowed(OfficialPackPreference.encodeMobileData(false)),
        )
        assertNull(downloadGateMessage(DownloadGate.Allowed))
    }

    @Test
    fun theDisclosureNamesTheHostAndWhatItSees() {
        assertTrue(OFFICIAL_PACK_DISCLOSURE.contains("github.com"))
        assertTrue(OFFICIAL_PACK_DISCLOSURE.contains("IP address"))
    }

    @Test
    fun automaticUpdateChecksAreOffUntilChosenAndFollowTheDownloadPolicy() {
        val day = 24L * 60 * 60 * 1000
        val now = 100 * day
        assertEquals(UpdateCheck.OFF, PackUpdatePreference.decode(null))
        assertEquals(UpdateCheck.OFF, PackUpdatePreference.decode("v2:hourly"))
        for (check in UpdateCheck.values()) {
            assertEquals(check, PackUpdatePreference.decode(PackUpdatePreference.encode(check)))
        }
        // Off never checks, however long ago the last check was.
        assertFalse(automaticUpdateCheckDue(UpdateCheck.OFF, null, now, DownloadGate.Allowed))
        // On: due the first time, then after the interval.
        assertTrue(automaticUpdateCheckDue(UpdateCheck.DAILY, null, now, DownloadGate.Allowed))
        assertFalse(automaticUpdateCheckDue(UpdateCheck.DAILY, now - day + 1, now, DownloadGate.Allowed))
        assertTrue(automaticUpdateCheckDue(UpdateCheck.DAILY, now - day, now, DownloadGate.Allowed))
        assertFalse(automaticUpdateCheckDue(UpdateCheck.WEEKLY, now - 6 * day, now, DownloadGate.Allowed))
        assertTrue(automaticUpdateCheckDue(UpdateCheck.WEEKLY, now - 7 * day, now, DownloadGate.Allowed))
        // A clock moved backwards does not stop checks for good.
        assertTrue(automaticUpdateCheckDue(UpdateCheck.WEEKLY, now + day, now, DownloadGate.Allowed))
        // Never without the disclosure, in Offline mode, offline or on mobile data when not allowed.
        for (blocked in listOf(
            DownloadGate.NeedsDisclosure,
            DownloadGate.WorkingOffline,
            DownloadGate.NoNetwork,
            DownloadGate.WifiOnly,
        )) {
            assertFalse(blocked.toString(), automaticUpdateCheckDue(UpdateCheck.DAILY, null, now, blocked))
        }
    }

    @Test
    fun anUpdateMessageSaysThePreviousVersionIsKept() {
        val switched = packUpdatedMessage("science-20261201", "science", switched = true)
        assertTrue(switched, switched.contains("switched to it") && switched.contains("science, is kept"))
        val installed = packUpdatedMessage("science-20261201", "science", switched = false)
        assertTrue(installed, installed.contains("kept and unchanged"))
    }
}
