package org.foundationlibrary.reader.rust

import android.content.Context
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.wiki_ffi.OnlinePage
import uniffi.wiki_ffi.OnlineSearchHit
import uniffi.wiki_ffi.WikipediaOnline

/**
 * MOB-002: read Wikipedia online through the shared Rust client (rustls with
 * Android's certificate verification). Every call makes requests: callers
 * must not use it while Work offline is on.
 */
class RustWikipediaOnline private constructor(private val online: WikipediaOnline) {
    suspend fun search(project: String, query: String, limit: Int = 20): List<OnlineSearchHit> =
        call { online.search(project, query, limit.toUInt()) }

    suspend fun openPage(project: String, pageId: Long, dark: Boolean): OnlinePage? =
        call { online.openPage(project, pageId.toULong(), dark) }

    suspend fun openTitle(project: String, title: String, dark: Boolean): OnlinePage? =
        call { online.openTitle(project, title, dark) }

    private suspend fun <T> call(block: () -> T): T = withContext(Dispatchers.IO) {
        requireOffMainThread()
        block()
    }

    companion object {
        @Volatile
        private var shared: RustWikipediaOnline? = null

        /** One client per process, created after certificate checks are set up. */
        suspend fun get(context: Context): RustWikipediaOnline = shared ?: withContext(Dispatchers.IO) {
            synchronized(this@Companion) {
                shared ?: run {
                    RustTls.init(context.applicationContext)
                    RustWikipediaOnline(WikipediaOnline()).also { shared = it }
                }
            }
        }
    }
}
