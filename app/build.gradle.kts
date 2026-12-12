// Runmax Android shell.
//
// Deliberately built without AppCompat, Compose, Play Services or any other
// AndroidX dependency: the whole app is one Activity, one foreground service and
// one View, and the Rust engine does the work. That keeps the APK near 1 MB,
// keeps cold start fast on a 2016 phone, and keeps minSdk at 24 (Android 7.0)
// instead of the 29 that Strava now requires.
plugins {
    id("com.android.application") version "8.7.3"
    id("org.jetbrains.kotlin.android") version "2.0.21"
}

android {
    namespace = "ai.runmax"
    compileSdk = 35

    defaultConfig {
        applicationId = "ai.runmax"
        minSdk = 24
        targetSdk = 35
        versionCode = 4
        versionName = "0.4.0"
        // Instrumentation only: it drives the app on an emulator in CI and never
        // ships. The app itself still has no dependency.
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        ndkVersion = "27.0.12077973"
        ndk {
            // 32-bit ARM matters: Android 7 era devices are often armv7.
            abiFilters += listOf("arm64-v8a", "armeabi-v7a", "x86_64")
        }
    }

    // Per-ABI APKs. The universal APK stays for sideloading convenience, but the
    // split builds are what a Play upload would use: an arm64 phone downloads
    // one lib, not three. This is the single largest size win available without
    // touching code (~40 % off the download for a 64-bit device).
    splits {
        abi {
            isEnable = true
            reset()
            include("arm64-v8a", "armeabi-v7a", "x86_64")
            isUniversalApk = true
        }
    }

    // Release signing is read from the environment (CI) or from a local
    // `runmax.keystore` Gradle property. The keystore is never committed; see
    // docs/11-release-signing.md. Without a keystore the release build stays
    // unsigned, which is the safe default for a pull request.
    val releaseStore = (
        System.getenv("RUNMAX_KEYSTORE")
            ?: project.findProperty("runmax.keystore") as String?
        )?.let { file(it) }
    val releaseStoreReady = releaseStore != null && releaseStore.exists()

    signingConfigs {
        create("release") {
            if (releaseStoreReady) {
                storeFile = releaseStore
                storePassword = System.getenv("RUNMAX_KEYSTORE_PASSWORD") ?: ""
                keyAlias = System.getenv("RUNMAX_KEY_ALIAS") ?: "runmax"
                keyPassword = System.getenv("RUNMAX_KEY_PASSWORD") ?: ""
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro",
            )
            if (releaseStoreReady) {
                signingConfig = signingConfigs.getByName("release")
            }
        }
        debug {
            isMinifyEnabled = false
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions {
        jvmTarget = "17"
    }

    packaging {
        // The Rust library is already stripped in the release profile.
        jniLibs.useLegacyPackaging = false
    }

    buildFeatures {
        buildConfig = true
    }

    testOptions {
        // The host tests only touch the pure Kotlin/JNI layer; Android calls in
        // untouched classes return zero instead of throwing.
        unitTests.isReturnDefaultValues = true
    }

    // Drop the Play dependency metadata block from the APK; it is only read by
    // the installer and costs a few KB in every build.
    dependenciesInfo {
        includeInApk = false
        includeInBundle = false
    }
}

// Build the Rust engine into jniLibs before the APK is packaged.
// The linker must be the NDK's clang wrapper for the target API level; cargo
// cannot guess it, and getting it wrong produces a confusing "linker not found".
val abiTargets = listOf(
    Triple("arm64-v8a", "aarch64-linux-android", "aarch64-linux-android24-clang"),
    Triple("armeabi-v7a", "armv7-linux-androideabi", "armv7a-linux-androideabi24-clang"),
    Triple("x86_64", "x86_64-linux-android", "x86_64-linux-android24-clang"),
)

val ndkBin = File(android.ndkDirectory, "toolchains/llvm/prebuilt/linux-x86_64/bin")
val rustTasks = abiTargets.map { (abi, target, clang) ->
    val envKey = target.uppercase().replace('-', '_')
    tasks.register<Exec>("cargo${abi.replace("-", "")}") {
        group = "runmax"
        description = "Build librunmax.so for $abi"
        val coreDir = rootProject.file("core")
        workingDir = coreDir
        environment("CARGO_TARGET_DIR", File(coreDir, "target").absolutePath)
        environment("CARGO_TARGET_${envKey}_LINKER", File(ndkBin, clang).absolutePath)
        environment("CARGO_TARGET_${envKey}_AR", File(ndkBin, "llvm-ar").absolutePath)
        environment("CC_$envKey", File(ndkBin, clang).absolutePath)
        environment("AR_$envKey", File(ndkBin, "llvm-ar").absolutePath)
        commandLine(
            "cargo", "build", "-p", "runmax-jni", "--release", "--target", target,
        )
        doLast {
            val out = File(coreDir, "target/$target/release/librunmax.so")
            if (!out.exists()) error("cargo did not produce $out")
            val dest = File(projectDir, "src/main/jniLibs/$abi/librunmax.so")
            dest.parentFile.mkdirs()
            out.copyTo(dest, overwrite = true)
        }
    }
}

tasks.register("cargoBuildAll") {
    group = "runmax"
    description = "Build the Rust engine for every packaged ABI"
    dependsOn(rustTasks)
}

tasks.matching { it.name == "preBuild" }.configureEach {
    dependsOn("cargoBuildAll")
}

// Same engine, built for this computer, so the unit tests can load the real
// library through the real JNI calls. No Android device or emulator is needed to
// test the recording, analysis and export path.
tasks.register<Exec>("cargoHost") {
    group = "runmax"
    description = "Build librunmax.so for the machine that runs the unit tests"
    workingDir = rootProject.file("core")
    environment("CARGO_TARGET_DIR", rootProject.file("core/target").absolutePath)
    commandLine("cargo", "build", "-p", "runmax-jni", "--release")
}

tasks.withType<Test>().configureEach {
    dependsOn("cargoHost")
    systemProperty("java.library.path", rootProject.file("core/target/release").absolutePath)
}

dependencies {
    // Test only. The app itself has no dependency: no Play Services, because
    // framework LocationManager is enough for a 1 Hz run recording.
    testImplementation("junit:junit:4.13.2")

    // Emulator tests (app/src/androidTest). Test APK only; the app APK does not
    // link these, so the shipped size is unchanged.
    androidTestImplementation("androidx.test:runner:1.6.2")
    androidTestImplementation("androidx.test.ext:junit:1.2.1")
}
