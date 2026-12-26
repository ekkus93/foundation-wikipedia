import java.security.MessageDigest
import java.util.Properties
import org.gradle.api.artifacts.component.ModuleComponentIdentifier
import org.gradle.api.artifacts.result.ResolvedComponentResult
import org.gradle.api.artifacts.result.ResolvedDependencyResult

// REL-002: the release signing key lives outside the repository. The
// properties file named by FOUNDATION_ANDROID_SIGNING gives `storeFile`,
// `storePasswordFile` (a file holding the password) and `keyAlias`. Without
// it the release APK is built unsigned and cannot be installed.
val releaseSigning: Properties? = System.getenv("FOUNDATION_ANDROID_SIGNING")
    ?.takeIf { it.isNotBlank() }
    ?.let { path -> Properties().apply { File(path).inputStream().use { load(it) } } }

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

android {
    namespace = "org.foundationlibrary.reader"
    compileSdk {
        version = release(37) { minorApiLevel = 1 }
    }

    defaultConfig {
        applicationId = "org.foundationlibrary.reader"
        minSdk = 26
        targetSdk = 35
        versionCode = 1
        versionName = "0.1.0"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }

    sourceSets {
        // MOB-001 instrumented tests read the committed synthetic fixture
        // pack directly from the repository's provenance-tracked fixtures.
        getByName("androidTest").assets.directories.add(rootProject.file("../fixtures/synthetic/wpack").path)
        // ADR 0010: the bundled embedding model (scripts/fetch_embedding_model.py).
        getByName("main").assets.directories.add(rootProject.file("../models").path)
    }

    androidResources {
        // llama.cpp reads the model from a file; an uncompressed asset copies fast.
        noCompress += "gguf"
        // The tiny test chat model in models/ is for wiki-local-model's
        // Rust tests only; no APK needs it.
        ignoreAssetsPatterns += "!test-stories260K.gguf"
    }

    signingConfigs {
        releaseSigning?.let { props ->
            create("release") {
                storeFile = File(props.getProperty("storeFile"))
                val password = File(props.getProperty("storePasswordFile")).readText().trim()
                storePassword = password
                keyAlias = props.getProperty("keyAlias")
                keyPassword = password
                storeType = "PKCS12"
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.findByName("release")
            // REL-002: released for 64-bit ARM phones only (Android 8.0+).
            ndk { abiFilters += "arm64-v8a" }
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    buildFeatures {
        compose = true
    }
    // REM-016.3: the Compose accessibility tests run on the JVM (Robolectric),
    // with the app's resources (fonts, themes).
    testOptions {
        unitTests.isIncludeAndroidResources = true
    }
}

// Explicit opt-in native build (MOB-001). assembleDebug does not depend on it,
// so the app still builds without a Rust toolchain; the committed Kotlin
// bindings call into libwiki_ffi.so only when it is packaged in jniLibs.
// RUST_ANDROID_ABIS selects ABIs (default arm64-v8a; CI adds x86_64).
tasks.register<Exec>("buildRustArm64") {
    group = "build"
    description = "Cross-compile wiki-ffi as Android native libraries (RUST_ANDROID_ABIS)"
    workingDir = rootProject.projectDir
    commandLine("bash", "scripts/build-rust-android.sh")
}

// ADR 0010: every APK bundles the exact embedding model; fail early if it is
// missing or different (fetch it with scripts/fetch_embedding_model.py).
val checkEmbeddingModel = tasks.register("checkEmbeddingModel") {
    val model = rootProject.file("../models/all-minilm.gguf")
    inputs.file(model).optional()
    doLast {
        check(model.isFile) {
            "Missing ${model.path}: run `python3 scripts/fetch_embedding_model.py`"
        }
        val digest = MessageDigest.getInstance("SHA-256")
        model.inputStream().use { input ->
            val buffer = ByteArray(1 shl 16)
            while (true) {
                val n = input.read(buffer)
                if (n < 0) break
                digest.update(buffer, 0, n)
            }
        }
        val hex = digest.digest().joinToString("") { byte -> String.format("%02x", byte) }
        check(hex == "797b70c4edf85907fe0a49eb85811256f65fa0f7bf52166b147fd16be2be4662") {
            "${model.path} is not the bundled embedding model ($hex)"
        }
    }
}
tasks.named("preBuild") { dependsOn(checkEmbeddingModel) }

tasks.register<Exec>("generateUniFfiKotlin") {
    group = "build"
    description = "Regenerate the committed UniFFI Kotlin bindings from the wiki-ffi exports"
    workingDir = rootProject.projectDir
    commandLine("bash", "scripts/generate-uniffi-kotlin.sh")
    inputs.dir(rootProject.file("../crates/wiki-ffi/src"))
    outputs.file(file("src/main/java/uniffi/wiki_ffi/wiki_ffi.kt"))
}

dependencies {
    // UniFFI Kotlin bindings load libwiki_ffi.so through JNA (AAR variant
    // bundles the Android JNA native dispatch library).
    implementation("net.java.dev.jna:jna:5.17.0@aar")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.10.2")
    // MOBPACK-002: folder imports resume after the app is killed or the phone restarts.
    implementation("androidx.work:work-runtime-ktx:2.10.1")
    // REM-021.6: PackJobService extends WorkManager's service, which is one of these.
    implementation("androidx.lifecycle:lifecycle-service:2.10.0")
    // Must equal the rustls-platform-verifier-android version in Cargo.lock
    // (guarded by scripts/test_android_verifier_pin.py). Its AAR adds the
    // INTERNET permission and a network security config that allows
    // cleartext only to CA revocation-list hosts.
    implementation("org.rustls:rustls-platform-verifier:0.2.0")
    testImplementation("junit:junit:4.13.2")
    // REM-016.3: Compose semantics on the JVM. Robolectric downloads its
    // Android image once, like any other test dependency.
    testImplementation("org.robolectric:robolectric:4.14.1")
    // REM-009.3: a WorkManager for the folder import's JVM tests.
    testImplementation("androidx.work:work-testing:2.10.1")
    testImplementation(platform("androidx.compose:compose-bom:2026.12.00"))
    testImplementation("androidx.compose.ui:ui-test-junit4")
    // Espresso 3.7 / runner 1.7: injects input on Android 16+ (the A54's
    // Android 17 removed InputManager.getInstance, which 3.5 called).
    androidTestImplementation("androidx.test:runner:1.7.0")
    androidTestImplementation("androidx.test:core:1.7.0")
    androidTestImplementation("androidx.test.ext:junit:1.3.0")
    androidTestImplementation("androidx.test.espresso:espresso-core:3.7.0")
    androidTestImplementation("org.jetbrains.kotlinx:kotlinx-coroutines-test:1.10.2")
    // MOB-003: long-press real WebView text and use its selection menu.
    androidTestImplementation("androidx.test.uiautomator:uiautomator:2.3.0")
    // MOB-002 reader UI test (versions from the Compose BOM).
    androidTestImplementation(platform("androidx.compose:compose-bom:2026.12.00"))
    androidTestImplementation("androidx.compose.ui:ui-test-junit4")
    androidTestImplementation("androidx.compose.ui:ui-test-junit4-accessibility")
    debugImplementation("androidx.compose.ui:ui-test-manifest")
    implementation(platform("androidx.compose:compose-bom:2026.12.00"))
    implementation("androidx.activity:activity-compose:1.10.1")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.material3:material3")
    // Material 3 stopped bringing the core icons in 1.4.0; the version comes from the BOM.
    implementation("androidx.compose.material:material-icons-core")
    implementation("androidx.compose.ui:ui-tooling-preview")
    debugImplementation("androidx.compose.ui:ui-tooling")
}

// REM-019.4: the shipped third-party notices are generated from
// android/runtime-dependencies.txt; fail if it no longer names exactly the
// libraries of the release classpath.
val checkThirdPartyNotices = tasks.register("checkThirdPartyNotices") {
    val listFile = rootProject.file("runtime-dependencies.txt")
    val resolved = configurations.named("releaseRuntimeClasspath")
        .flatMap { it.incoming.resolutionResult.rootComponent }
        .map { root ->
            val seen = mutableSetOf<ResolvedComponentResult>()
            val pending = mutableListOf(root)
            while (pending.isNotEmpty()) {
                val next = pending.removeAt(pending.lastIndex)
                if (seen.add(next)) {
                    next.dependencies.filterIsInstance<ResolvedDependencyResult>()
                        .filterNot { it.isConstraint }
                        .forEach { pending.add(it.selected) }
                }
            }
            seen.map { it.id }.filterIsInstance<ModuleComponentIdentifier>()
                .map { "${it.group}:${it.module}:${it.version}" }.sorted()
        }
    inputs.file(listFile)
    doLast {
        val listed = listFile.readLines().filter { it.isNotBlank() }.sorted()
        val actual = resolved.get()
        check(listed == actual) {
            "android/runtime-dependencies.txt is out of date.\n" +
                "Missing: ${actual - listed.toSet()}\nExtra: ${listed - actual.toSet()}\n" +
                "Update it, then run python3 scripts/generate_third_party_notices.py"
        }
    }
}
tasks.named("preBuild") { dependsOn(checkThirdPartyNotices) }
