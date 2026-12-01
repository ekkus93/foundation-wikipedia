package org.foundationlibrary.reader

import org.foundationlibrary.reader.rust.WikiNative
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class WikiNativeTest {
    private fun cpu(vararg features: String) = features.joinToString("\n\n") {
        "processor\t: 0\nBogoMIPS\t: 38.40\nFeatures\t: $it\nCPU implementer\t: 0x41"
    }

    @Test
    fun theDotProductLibraryIsUsedOnlyWhenEveryCpuHasTheInstructions() {
        assertTrue(WikiNative.cpuReportsDotProduct(cpu("fp asimd aes asimddp sha512", "fp asimd asimddp")))
        // A big.LITTLE phone whose little cores lack them would crash.
        assertFalse(WikiNative.cpuReportsDotProduct(cpu("fp asimd asimddp", "fp asimd aes")))
        assertFalse(WikiNative.cpuReportsDotProduct(cpu("fp asimd asimdhp asimdrdm")))
        assertFalse(WikiNative.cpuReportsDotProduct("flags\t: fpu sse4_2 avx2"))
        assertFalse(WikiNative.cpuReportsDotProduct(""))
    }
}
