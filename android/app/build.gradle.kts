plugins { id("com.android.application") }

android {
    namespace = "io.github.dimitrimabom.rlc"
    compileSdk = 36
    defaultConfig {
        applicationId = "io.github.dimitrimabom.rlc"
        minSdk = 24
        targetSdk = 36
        versionCode = 24
        versionName = "0.7.0"
        ndk { abiFilters += if (project.hasProperty("emu")) listOf("x86_64") else listOf("armeabi-v7a", "arm64-v8a") }      // les télés sont souvent en 32 bits, les téléphones en 64
    }
    // même signature que les APK déjà installés : Android refuse une mise à jour signée autrement
    buildTypes { release { signingConfig = signingConfigs.getByName("debug") } }
    lint { checkReleaseBuilds = false }
    compileOptions { sourceCompatibility = JavaVersion.VERSION_17; targetCompatibility = JavaVersion.VERSION_17 }
    packaging { jniLibs { useLegacyPackaging = true } }               // moteur compressé : APK plus léger à télécharger
}

dependencies { implementation("org.videolan.android:libvlc-all:3.7.8") }
