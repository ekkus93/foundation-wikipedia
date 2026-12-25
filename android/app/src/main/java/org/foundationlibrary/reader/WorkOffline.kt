package org.foundationlibrary.reader

import android.content.Context
import android.content.SharedPreferences
import uniffi.wiki_ffi.setWorkOffline

/** Why a chat with a model server is not asked. */
const val WORK_OFFLINE_BLOCKS_CHAT =
    "Work offline is on: this assistant uses a server. Turn Work offline off, or choose " +
        "the on-device model."

/** Why a model server cannot be found or tested. */
const val WORK_OFFLINE_BLOCKS_SERVER_SETTINGS =
    "Work offline is on: this uses a server, on this phone or elsewhere, so finding and " +
        "testing are unavailable. Turn Work offline off, or choose the on-device model."

/** Shown with the unfinished answer the switch stopped. */
const val WORK_OFFLINE_STOPPED_ANSWER = "Stopped: Work offline was turned on."
const val STOPPED_DRAFT_LABEL = "Stopped, unfinished – citations not checked"

/**
 * Whether Work offline forbids asking [choice]: every model server, on the
 * internet, the local network or this phone. Only the model inside the app
 * needs no network.
 */
fun aiServerBlocked(choice: ChatChoice?, workOffline: Boolean): Boolean =
    workOffline && (choice is ChatChoice.Hosted || choice is ChatChoice.Local)

/**
 * Tells Rust the value of the Work offline switch. Rust makes the app's
 * connections (AI servers, packs, models, Wikipedia) and refuses all of them,
 * and stops those running, while the switch is on; see
 * `wiki_core::work_offline`. The screens check the switch too, to say why.
 */
object WorkOfflineSwitch {
    /** Replaced by JVM tests, which have no native library. */
    internal var native: (Boolean) -> Unit = { setWorkOffline(it) }

    // Held here: SharedPreferences keeps only a weak reference.
    private var listener: SharedPreferences.OnSharedPreferenceChangeListener? = null

    /** Tell Rust the stored value now, and every later change. */
    fun start(context: Context) {
        val preferences = context.getSharedPreferences(ReaderOfflinePreference.FILE, Context.MODE_PRIVATE)
        val changed = SharedPreferences.OnSharedPreferenceChangeListener { prefs, key ->
            // A null key: the file was cleared.
            if (key == null || key == ReaderOfflinePreference.KEY) apply(stored(prefs))
        }
        listener = changed
        preferences.registerOnSharedPreferenceChangeListener(changed)
        // Rust starts with the switch off, so there is nothing to say (and
        // no library to load yet) unless it is on.
        if (stored(preferences)) apply(true)
    }

    fun apply(workOffline: Boolean) {
        try {
            native(workOffline)
        } catch (_: LinkageError) {
            // No native library: nothing in Rust can make a request.
        }
    }

    private fun stored(preferences: SharedPreferences): Boolean = try {
        ReaderOfflinePreference.decode(preferences.getString(ReaderOfflinePreference.KEY, null))
    } catch (_: ClassCastException) {
        true
    }
}
