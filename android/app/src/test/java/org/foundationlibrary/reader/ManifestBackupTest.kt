package org.foundationlibrary.reader

import java.io.File
import javax.xml.parsers.DocumentBuilderFactory
import org.junit.Assert.assertEquals
import org.junit.Test

/**
 * Owner decision (2026-12-20): app data is excluded from Android backup and
 * device-to-device transfer. The app's own manifest sets both attributes
 * (its values win over any library's in manifest merging); the device test
 * BackupExclusionTest checks the installed result and the rules' contents.
 */
class ManifestBackupTest {
    @Test
    fun theManifestTurnsBackupOffAndNamesTheExclusionRules() {
        val factory = DocumentBuilderFactory.newInstance().apply { isNamespaceAware = true }
        val manifest = factory.newDocumentBuilder().parse(File("src/main/AndroidManifest.xml"))
        val application = manifest.getElementsByTagName("application").item(0) as org.w3c.dom.Element
        val android = "http://schemas.android.com/apk/res/android"
        assertEquals("false", application.getAttributeNS(android, "allowBackup"))
        assertEquals(
            "@xml/data_extraction_rules",
            application.getAttributeNS(android, "dataExtractionRules"),
        )
    }
}
