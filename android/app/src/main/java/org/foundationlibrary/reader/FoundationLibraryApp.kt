package org.foundationlibrary.reader

import android.app.Application
import android.util.Log
import org.foundationlibrary.reader.rust.WikiNative

/** Picks the native library before anything calls into Rust (LOCAL-003). */
class FoundationLibraryApp : Application() {
    override fun onCreate() {
        super.onCreate()
        Log.i("FoundationLibrary", "native library: ${WikiNative.library()}")
        WorkOfflineSwitch.start(this)
    }
}
