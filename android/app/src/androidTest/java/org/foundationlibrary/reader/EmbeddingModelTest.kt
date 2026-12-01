package org.foundationlibrary.reader

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.wiki_ffi.LibraryException

/**
 * ADR 0010 on device: the APK bundles the embedding model, the app installs
 * and loads it, and an installed article's passage vectors can be prepared
 * with the on-device llama.cpp runtime.
 */
@RunWith(AndroidJUnit4::class)
class EmbeddingModelTest {
    @Test
    fun theBundledModelLoadsAndPreparesAnArticlesVectors(): Unit = runBlocking {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val library = OfflineLibraryHolder.get(context)
        assertTrue("the bundled model did not load", OfflineLibraryHolder.awaitEmbeddingModel())
        val pack = File(context.cacheDir, "embedding-sample-v2.wpack")
        InstrumentationRegistry.getInstrumentation().context.assets
            .open("android-sample-v2.wpack").use { input ->
                pack.outputStream().use { input.copyTo(it) }
            }
        try {
            library.installPack(pack, acceptCustomPack = true)
        } catch (_: LibraryException.AlreadyInstalled) {
            // A previous test in this process installed it.
        }
        library.activate("android-sample")
        pack.delete()
        assertTrue(library.prepareArticleVectors("enwiki", 2))
    }
}
