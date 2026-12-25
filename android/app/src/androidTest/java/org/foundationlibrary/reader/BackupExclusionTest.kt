package org.foundationlibrary.reader

import android.content.pm.ApplicationInfo
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.xmlpull.v1.XmlPullParser

/**
 * Owner decision (2026-12-20): nothing the app keeps leaves the device
 * through Android backup or device-to-device transfer, and the Privacy &
 * Network page says so. Checked on the installed app, after manifest
 * merging: backup is off, and the data extraction rules Android 12+ applies
 * (it ignores allowBackup for device transfer) exclude every storage domain
 * from both cloud backup and device transfer.
 */
@RunWith(AndroidJUnit4::class)
class BackupExclusionTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext

    @Test
    fun noAppDataIsIncludedInBackupsOrTransfers() {
        val info = context.applicationInfo
        assertEquals(0, info.flags and ApplicationInfo.FLAG_ALLOW_BACKUP)
        assertTrue(
            listOf(true, false).all { offline ->
                androidNetworkDisclosures(offline).any {
                    context.getString(it).contains("is included in Android backups")
                }
            },
        )
        // The manifest names these rules (pinned by ManifestBackupTest).
        val excluded = mutableMapOf<String, MutableSet<String>>()
        var section: String? = null
        context.resources.getXml(R.xml.data_extraction_rules).use { xml ->
            while (xml.next() != XmlPullParser.END_DOCUMENT) {
                if (xml.eventType != XmlPullParser.START_TAG) continue
                when (xml.name) {
                    "cloud-backup", "device-transfer" -> section = xml.name
                    "include" -> throw AssertionError("nothing may be included: $section")
                    "exclude" -> {
                        assertEquals(".", xml.getAttributeValue(null, "path"))
                        excluded.getOrPut(section!!) { mutableSetOf() } +=
                            xml.getAttributeValue(null, "domain")
                    }
                }
            }
        }
        for (name in listOf("cloud-backup", "device-transfer")) {
            assertEquals(name, ALL_DOMAINS, excluded[name])
        }
    }

    private companion object {
        val ALL_DOMAINS = setOf(
            "root", "file", "database", "sharedpref", "external",
            "device_root", "device_file", "device_database", "device_sharedpref",
        )
    }
}
