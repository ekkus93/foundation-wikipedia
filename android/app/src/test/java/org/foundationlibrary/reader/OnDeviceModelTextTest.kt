package org.foundationlibrary.reader

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.wiki_ffi.ChatException
import uniffi.wiki_ffi.OnDeviceChatProblem
import uniffi.wiki_ffi.OnDeviceModelException
import uniffi.wiki_ffi.OnDeviceModelInfo
import uniffi.wiki_ffi.OnDeviceModelState
import uniffi.wiki_ffi.OnDeviceProblem

class OnDeviceModelTextTest {
    private fun model(state: OnDeviceModelState, selected: Boolean = false) = OnDeviceModelInfo(
        id = "qwen3.5-0.8b-q4_0",
        name = "Qwen3.5 0.8B",
        source = "ggml-org/Qwen3.5-0.8B-GGUF @ 1c0b5292",
        license = "Apache-2.0",
        licenseUrl = "https://www.apache.org/licenses/LICENSE-2.0",
        bytes = 563_036_064uL,
        recommended = true,
        state = state,
        selected = selected,
        downloadProblems = emptyList(),
    )

    @Test
    fun memoryThresholdsAreNamedAsThePhoneIsSold() {
        // Android reports about 5.3 GiB on a "6 GB" phone (ADR 0011).
        assertTrue(onDeviceProblemText(OnDeviceProblem.TooLittleMemory((7uL shl 30))).contains("8 GB"))
        assertTrue(onDeviceProblemText(OnDeviceProblem.TooLittleMemory((5uL shl 30))).contains("6 GB"))
        assertTrue(onDeviceProblemText(OnDeviceProblem.NoDotProduct).contains("dot product"))
        assertTrue(onDeviceProblemText(OnDeviceProblem.TooLittleStorage(619_339_670uL)).contains("590.6 MB"))
    }

    @Test
    fun theStatusSaysHowMuchIsDownloadedAndWhetherChatUsesIt() {
        assertEquals("Not downloaded · 537.0 MB", onDeviceModelStatus(model(OnDeviceModelState.NotDownloaded)))
        assertEquals(
            "Partly downloaded: 100.0 MB of 537.0 MB",
            onDeviceModelStatus(model(OnDeviceModelState.Partial(100uL shl 20))),
        )
        assertEquals("Installed · used for chat", onDeviceModelStatus(model(OnDeviceModelState.Installed, true)))
        assertTrue(onDeviceModelStatus(model(OnDeviceModelState.NeedsCheck)).contains("verify or remove"))
    }

    @Test
    fun aFailedDownloadSaysWhatWasKept() {
        assertTrue(onDeviceModelErrorMessage(OnDeviceModelException.Network()).contains("kept"))
        assertTrue(onDeviceModelErrorMessage(OnDeviceModelException.VerificationFailed()).contains("deleted"))
        val unqualified = OnDeviceModelException.Unqualified(listOf(OnDeviceProblem.NotArm64))
        assertEquals("This phone's processor type is not supported.", onDeviceModelErrorMessage(unqualified))
    }

    @Test
    fun onDeviceChatFailuresSayWhyAndThatNothingWasSent() {
        for (reason in OnDeviceChatProblem.entries) {
            assertTrue(reason.name, onDeviceUnavailableText(reason).endsWith("Nothing was sent."))
        }
        assertTrue(onDeviceUnavailableText(OnDeviceChatProblem.TOO_HOT).contains("cooled down"))
        assertTrue(onDeviceUnavailableText(OnDeviceChatProblem.LOW_MEMORY).contains("memory"))
        assertTrue(chatErrorMessage(ChatException.OnDeviceFailed()).contains("Nothing was sent"))
        // A slow on-device answer is not blamed on a provider or the network.
        assertTrue(chatErrorMessage(ChatException.Timeout(), onDevice = true).contains("on-device"))
        assertEquals("The provider did not respond in time.", chatErrorMessage(ChatException.Timeout()))
        assertTrue(onDeviceProblemText(OnDeviceProblem.TooHot).contains("too hot"))
    }

    @Test
    fun theDisclosureNamesTheHostAndPromisesNothingElseLeaves() {
        assertTrue(ON_DEVICE_MODEL_DISCLOSURE.contains("huggingface.co"))
        assertTrue(ON_DEVICE_MODEL_DISCLOSURE.contains("needs no network"))
        assertFalse(OnDeviceModelPreference.disclosureAccepted(null))
        assertTrue(OnDeviceModelPreference.disclosureAccepted(OnDeviceModelPreference.encodeDisclosure()))
    }
}
