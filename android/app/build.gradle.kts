plugins {
    id("com.android.application")
}

// Version from the release tag (CI passes -PappVersion=0.7.0).
val appVersion = (project.findProperty("appVersion") as String?) ?: "0.0.0"
val versionParts = appVersion.split(".").map { it.toIntOrNull() ?: 0 } + listOf(0, 0, 0)

android {
    namespace = "gg.br1.player"
    compileSdk = 35

    defaultConfig {
        applicationId = "gg.br1.player"
        // AAudio (the audio output) needs Android 8.0.
        minSdk = 26
        targetSdk = 34
        versionCode = versionParts[0] * 10000 + versionParts[1] * 100 + versionParts[2]
        versionName = appVersion
        ndk {
            abiFilters += listOf("arm64-v8a")
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            // Signed with the debug key so the APK installs by hand. A Play
            // Store build would need a release key.
            signingConfig = signingConfigs.getByName("debug")
        }
    }
}
