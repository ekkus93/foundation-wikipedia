package org.foundationlibrary.reader

import org.foundationlibrary.reader.rust.RustOfflineLibrary
import uniffi.wiki_ffi.LibraryPack
import uniffi.wiki_ffi.PackKind
import uniffi.wiki_ffi.ReaderPage

/**
 * The digest of the installed article pack an open article is read from, for
 * "Manage image volumes". A page does not say; a search for its title does
 * ([found]: the pack of the hit with its page ID). Without that, the one
 * article pack that uses every volume the article [lacks]; null when that
 * names no pack or several.
 */
internal fun packHolding(packs: List<LibraryPack>, found: String?, lacks: Set<String>): String? {
    val articles = packs.filter { it.kind == PackKind.ARTICLES }
    articles.firstOrNull { it.digest == found }?.let { return it.digest }
    if (lacks.isEmpty()) return null
    return articles.filter { pack -> pack.volumes.map { it.lineage }.containsAll(lacks) }
        .singleOrNull()?.digest
}

/** [packHolding] for [page]; null when the library cannot say. */
internal suspend fun packOfArticle(library: RustOfflineLibrary?, page: ReaderPage): String? {
    library ?: return null
    return try {
        val found = try {
            library.search(page.title)
                .firstOrNull { it.project == page.project && it.pageId == page.pageId }?.pack
        } catch (error: Exception) {
            error.rethrowIfCancelled()
            // Search may need rebuilding; the volumes can still say.
            null
        }
        val lacks = page.unavailableImages.mapNotNull { it.volume?.lineage }.toSet()
        packHolding(library.listPacks(), found, lacks)
    } catch (error: Exception) {
        error.rethrowIfCancelled()
        null
    }
}
