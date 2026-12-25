package org.foundationlibrary.reader

import android.content.Context
import kotlinx.coroutines.CancellationException

/** The official-pack download policy as the settings and the network stand now. */
internal fun packDownloadGate(context: Context, neededBytes: Long? = null): DownloadGate {
    val prefs = context.getSharedPreferences(ReaderOfflinePreference.FILE, Context.MODE_PRIVATE)
    return officialDownloadGate(
        disclosureAccepted = OfficialPackPreference.disclosureAccepted(
            prefs.getString(OfficialPackPreference.DISCLOSURE_KEY, null),
        ),
        workingOffline = ReaderOfflinePreference.decode(
            prefs.getString(ReaderOfflinePreference.KEY, null),
        ),
        network = currentDownloadNetwork(context),
        allowMobileData = OfficialPackPreference.mobileDataAllowed(
            prefs.getString(OfficialPackPreference.MOBILE_DATA_KEY, null),
        ),
        neededBytes = neededBytes,
        availableBytes = neededBytes?.let { allocatableBytes(context) },
    )
}

/**
 * UPD-002: the automatic official-pack update check, run once at app start.
 * It only refreshes the signed pack list, and only when the user turned it
 * on, the interval has passed and the download policy allows a request
 * without asking. It never downloads or installs a pack. Returns how many
 * installed packs have updates, or `null` if it did not run or failed.
 */
suspend fun runAutomaticUpdateCheck(context: Context): Int? {
    val prefs = context.getSharedPreferences(ReaderOfflinePreference.FILE, Context.MODE_PRIVATE)
    val (check, last, gate) = try {
        Triple(
            PackUpdatePreference.decode(prefs.getString(PackUpdatePreference.CHECK_KEY, null)),
            prefs.getLong(PackUpdatePreference.LAST_CHECK_KEY, -1L).takeIf { it >= 0 },
            packDownloadGate(context),
        )
    } catch (_: ClassCastException) {
        // A stored value of the wrong type never turns network use on.
        return null
    }
    val now = System.currentTimeMillis()
    if (!automaticUpdateCheckDue(check, last, now, gate)) return null
    // The attempt counts, so a failing network is not retried at every start.
    prefs.edit().putLong(PackUpdatePreference.LAST_CHECK_KEY, now).apply()
    return try {
        val library = OfflineLibraryHolder.get(context)
        library.refreshOfficialCatalog(context.applicationContext)
            .packs.count { it.updatesVersion != null }
    } catch (error: CancellationException) {
        throw error
    } catch (ignored: Exception) {
        ignored.rethrowIfCancelled()
        null
    }
}
