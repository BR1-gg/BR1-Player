// The Android shell around BR1 Player. The app itself is the Rust library
// (src/android.rs), built by cargo-ndk into app/src/main/jniLibs; this
// project only packages it as an APK with a NativeActivity (no Java code).
pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositories {
        google()
        mavenCentral()
    }
}

rootProject.name = "BR1Player"
include(":app")
