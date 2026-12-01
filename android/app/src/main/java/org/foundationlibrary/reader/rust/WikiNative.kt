package org.foundationlibrary.reader.rust

import android.os.Build
import java.io.File

/**
 * Chooses the native library once per process, before any UniFFI call
 * (ADR 0011, LOCAL-003). arm64 builds carry two copies of wiki-ffi:
 * `libwiki_ffi.so` for any ARMv8 CPU and `libwiki_ffi_dotprod.so`, whose
 * llama.cpp kernels use the ARMv8.2 dot-product instructions (about 3×
 * faster prompts). The faster one is used only when the CPU reports them;
 * running it elsewhere would crash on an illegal instruction.
 */
object WikiNative {
    const val BASELINE = "wiki_ffi"
    const val DOT_PRODUCT = "wiki_ffi_dotprod"
    private const val OVERRIDE = "uniffi.component.wiki_ffi.libraryOverride"

    @Volatile
    private var chosen: String? = null

    /** The library in use; loads the dot-product one when it applies. */
    @Synchronized
    fun library(): String {
        chosen?.let { return it }
        val name = if (Build.SUPPORTED_ABIS.firstOrNull() == "arm64-v8a" &&
            cpuReportsDotProduct(readCpuInfo()) && loads(DOT_PRODUCT)
        ) {
            // UniFFI's bindings (JNA) then open the same library.
            System.setProperty(OVERRIDE, DOT_PRODUCT)
            DOT_PRODUCT
        } else {
            BASELINE
        }
        chosen = name
        return name
    }

    /** Whether `/proc/cpuinfo` lists the `asimddp` feature on every CPU. */
    internal fun cpuReportsDotProduct(cpuInfo: String): Boolean {
        val features = cpuInfo.lineSequence()
            .filter { it.substringBefore(':').trim() == "Features" }
            .map { it.substringAfter(':').trim().split(Regex("\\s+")) }
            .toList()
        return features.isNotEmpty() && features.all { "asimddp" in it }
    }

    private fun readCpuInfo(): String = try {
        File("/proc/cpuinfo").readText()
    } catch (_: Exception) {
        ""
    }

    private fun loads(name: String): Boolean = try {
        System.loadLibrary(name)
        true
    } catch (_: UnsatisfiedLinkError) {
        false
    }
}
