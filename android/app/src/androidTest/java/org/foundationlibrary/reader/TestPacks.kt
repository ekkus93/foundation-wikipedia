package org.foundationlibrary.reader

import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import org.foundationlibrary.reader.rust.RustOfflineLibrary
import uniffi.wiki_ffi.LibraryException

/** The committed article pack whose figures are in [IMAGE_VOLUME_FIXTURE]. */
const val IMAGE_PACK_FIXTURE = "android-images.wpack"

/** The image volume [IMAGE_PACK_FIXTURE] uses. */
const val IMAGE_VOLUME_FIXTURE = "android-images-volume.wpack"

/**
 * Install the committed test packs [assets] (from the test APK's assets) into
 * [library], in order, skipping any already installed by an earlier test.
 * Image volumes go before the article packs that use them.
 */
suspend fun installFixturePacks(library: RustOfflineLibrary, vararg assets: String) {
    val instrumentation = InstrumentationRegistry.getInstrumentation()
    for (asset in assets) {
        val copy = File(instrumentation.targetContext.cacheDir, "fixture-$asset")
        instrumentation.context.assets.open(asset).use { input ->
            copy.outputStream().use { input.copyTo(it) }
        }
        try {
            library.installPack(copy, acceptCustomPack = true)
        } catch (_: LibraryException.AlreadyInstalled) {
            // A previous test in this process installed it.
        } finally {
            copy.delete()
        }
    }
}
