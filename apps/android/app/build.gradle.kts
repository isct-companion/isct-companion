plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
    id("org.jetbrains.kotlin.plugin.serialization")
}

// The Core SDK built by `yarn sdk:android` (bindings/kotlin/README.md).
val coreAar = rootDir.resolve("../../bindings/kotlin/artifacts/app-core.aar")
// Its R8 rules, also packed into the AAR as its consumer rules.
val coreRules = rootDir.resolve("../../bindings/kotlin/consumer-rules.pro")

/** The Kotlin half of rustls-platform-verifier must match the Rust crate in
 * the SDK exactly, so its version is read from the workspace Cargo.lock
 * (the crate's documented Gradle setup). */
abstract class RustlsVersion : ValueSource<String, RustlsVersion.Params> {
    interface Params : ValueSourceParameters {
        val lockFile: RegularFileProperty
    }

    override fun obtain(): String {
        val lines = parameters.lockFile.get().asFile.readLines()
        val index = lines.indexOfFirst { it.trim() == "name = \"$CRATE\"" }
        return lines.drop(index + 1)
            .takeIf { index >= 0 }
            ?.firstOrNull { it.trimStart().startsWith("version = ") }
            ?.substringAfter('"')
            ?.substringBefore('"')
            ?.takeIf { it.isNotEmpty() }
            ?: error("$CRATE not found in Cargo.lock")
    }

    companion object {
        const val CRATE = "rustls-platform-verifier-android"
    }
}

val rustlsPlatformVerifierVersion = providers.of(RustlsVersion::class.java) {
    parameters.lockFile.set(rootProject.layout.projectDirectory.file("../../Cargo.lock"))
}

configurations.configureEach {
    resolutionStrategy.eachDependency {
        if (requested.group == "org.rustls" && requested.name == "rustls-platform-verifier") {
            useVersion(rustlsPlatformVerifierVersion.get())
            because("must match ${RustlsVersion.CRATE} in Cargo.lock")
        }
    }
}

android {
    namespace = "app.isctcompanion"
    compileSdk = 37
    // Strips the Core library's debug symbols when packaging.
    ndkVersion = "28.2.13676358"

    defaultConfig {
        applicationId = "app.isctcompanion"
        // The Core SDK's floor (docs/core-ffi.md).
        minSdk = 34
        targetSdk = 35
        // Release builds take both from the tag (.github/workflows/android-release.yml).
        versionCode = providers.gradleProperty("appVersionCode").orNull?.toInt() ?: 1
        versionName = providers.gradleProperty("appVersionName").orNull ?: "1.0.0"
        // The app ships for arm64 phones only. Without the filter, every
        // dependency's other ABIs (x86, armeabi-v7a, mips) are packaged too,
        // although the Core library exists for none of them.
        ndk { abiFilters += "arm64-v8a" }
    }

    // The release key lives only in CI secrets; without it, release builds
    // stay unsigned and the workflow ships the debug-signed APK instead.
    val releaseKeystore = providers.environmentVariable("ANDROID_KEYSTORE_FILE").orNull
    signingConfigs {
        if (releaseKeystore != null) {
            create("release") {
                storeFile = file(releaseKeystore)
                storePassword = providers.environmentVariable("ANDROID_KEYSTORE_PASSWORD").get()
                keyAlias = providers.environmentVariable("ANDROID_KEY_ALIAS").get()
                keyPassword = providers.environmentVariable("ANDROID_KEY_PASSWORD").get()
            }
        }
    }

    buildTypes {
        release {
            if (releaseKeystore != null) signingConfig = signingConfigs.getByName("release")
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), coreRules, "proguard-rules.pro")
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    buildFeatures {
        compose = true
    }
    // The desktop's UI catalogs (ja.json, zh.json), read by `Localizer`, the
    // OTP setup guides' screenshots and step list, and the read-only Markdown
    // page (`MarkdownView`, built by `yarn markdown-viewer`).
    sourceSets {
        getByName("main") {
            assets.directories.add("../../../resources/locales")
            assets.directories.add("../../../resources/otp-guide")
            assets.directories.add("../../../resources/markdown-viewer")
            // The campus map's offline label glyphs (`scripts/android/map-glyphs.mjs`).
            assets.directories.add("../../../resources/map-glyphs")
        }
    }
    // Only the app's languages (resources/locales, res/values-ja, values-zh).
    // Libraries translate into regions rather than bare languages
    // (values-zh-rCN, values-en-rGB), so those are named too and library
    // strings keep following the system locale.
    androidResources {
        localeFilters += listOf(
            "en", "en-rAU", "en-rCA", "en-rGB", "en-rIN",
            "ja",
            "zh", "zh-rCN", "zh-rHK", "zh-rTW",
        )
    }
    // The APK is sideloaded from GitHub and the in-app updater downloads all
    // of it on every update, so transfer size beats install size: native
    // libraries and dex are stored compressed and extracted at install.
    packaging {
        jniLibs.useLegacyPackaging = true
        dex.useLegacyPackaging = true
    }
}

dependencies {
    testImplementation("junit:junit:4.13.2")
    implementation(files(coreAar))
    implementation("net.java.dev.jna:jna:5.17.0@aar")
    // Versioned from Cargo.lock above.
    implementation("org.rustls:rustls-platform-verifier")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.11.0")
    implementation("androidx.annotation:annotation-jvm:1.11.0")

    // material3 1.4.0 at least: its top app bar no longer measures a negative
    // height once a collapsed large title is squeezed (keyboard, split screen).
    implementation(platform("androidx.compose:compose-bom:2026.09.00"))
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-extended")
    implementation("androidx.activity:activity-compose:1.13.0")
    implementation("androidx.browser:browser:1.10.0")
    // The sites' looks at document start (WebViewCompat.addDocumentStartJavaScript).
    implementation("androidx.webkit:webkit:1.18.0")
    implementation("androidx.lifecycle:lifecycle-process:2.11.0")
    implementation("androidx.glance:glance-appwidget:1.2.0")
    implementation("androidx.work:work-runtime-ktx:2.12.0")
    implementation("androidx.navigation:navigation-compose:2.10.2")
    // Photographing a paper exam: edge finding and straightening, run by
    // Google Play services (the button hides without them).
    implementation("com.google.android.gms:play-services-mlkit-document-scanner:16.0.0")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.11.0")
    // Pull to refresh around the school WebView, which Compose's nested
    // scrolling cannot see into.
    implementation("androidx.swiperefreshlayout:swiperefreshlayout:1.2.0")
    // Matrix live scanning: YUV frames for Core's camera session.
    implementation("androidx.camera:camera-camera2:1.6.2")
    implementation("androidx.camera:camera-lifecycle:1.6.2")
    // The live preview and tap-to-focus points, as the system camera shows them.
    implementation("androidx.camera:camera-view:1.6.2")
    // OTP QR codes: Google's scanner UI for the camera, ML Kit for screenshots.
    // Both run in Google Play services, which also holds the barcode model
    // (the bundled ML Kit adds about 5 MB of native code per ABI).
    implementation("com.google.android.gms:play-services-code-scanner:16.1.0")
    implementation("com.google.android.gms:play-services-mlkit-barcode-scanning:18.3.1")
    constraints {
        implementation("com.google.firebase:firebase-components:20.0.0") {
            because("This release keeps the registrar constructors that ML Kit calls by reflection")
        }
    }
    // The Matrix letter model's runtime. Core opens its native library through
    // the TFLite C API (crates/tool-matrix/src/engine/backend/letters/litert.rs); bundled,
    // not the Play services build, so phones without Google services read the
    // card too.
    // Only its native library is used: the Kotlin API it brings is built
    // with a newer Kotlin than this app's and is never called.
    implementation("com.google.ai.edge.litert:litert:2.3.2") {
        exclude(group = "com.google.ai.edge.litert", module = "litert-api")
    }
    // The campus map's drawing surface (features/map): MapLibre over
    // OpenFreeMap's tiles, which need no key and no Google Play services.
    // 13.x is the API the map view is written against.
    implementation("org.maplibre.gl:android-sdk:13.7.1")
    // Google Drive: the authorization API hands Core drive.appdata tokens.
    implementation("com.google.android.gms:play-services-auth:22.0.0")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-play-services:1.11.0")
}
