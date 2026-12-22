package org.foundationlibrary.reader

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * REM-015.5: "The app sends no analytics or usage data." No library for it
 * is on the app's classpath (which holds its transitive dependencies) or in
 * the Rust workspace's lock file, from which the native library is built.
 */
class NoTelemetryTest {
    private val banned = Regex(
        "sentry|telemetry|analytics|posthog|mixpanel|amplitude|datadog|bugsnag|rollbar|" +
            "crashlytics|firebase|plausible|matomo|fullstory|hotjar|newrelic|appcenter|" +
            "play-services|gms[/\\\\]",
        RegexOption.IGNORE_CASE,
    )

    @Test
    fun noAnalyticsOrCrashReportingLibraryIsOnTheClasspath() {
        val classpath = System.getProperty("java.class.path").orEmpty().split(File.pathSeparator)
        assertTrue("$classpath", classpath.any { "work-runtime" in it })
        // Library names only: the path to a checkout could contain anything.
        val names = classpath.map { it.substringAfter("/caches/", File(it).name) }
        assertEquals(emptyList<String>(), names.filter { banned.containsMatchIn(it) })
    }

    @Test
    fun noAnalyticsCrateIsInTheRustLockFile() {
        val names = File("../../Cargo.lock").readLines()
            .filter { it.startsWith("name = ") }
            .map { it.removePrefix("name = ").trim('"') }
        assertTrue("parsed Cargo.lock", names.size > 100 && "wiki-ffi" in names)
        assertEquals(emptyList<String>(), names.filter { banned.containsMatchIn(it) })
    }
}
