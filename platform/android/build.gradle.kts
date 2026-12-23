plugins {
    id("com.android.library") version "8.7.3"
    id("org.jetbrains.kotlin.android") version "2.0.21"
}

android {
    namespace = "dev.qorvexa.accessibility"
    compileSdk = 35

    defaultConfig {
        minSdk = 23
    }

    sourceSets["main"].jniLibs.srcDirs("src/main/jniLibs")
}


// Build libqorvexa.so for all supported Android ABIs on demand.
// This task is intentionally not attached to preBuild: normal Gradle sync/build
// remains usable without a local Rust toolchain, while native packaging is explicit.
tasks.register<Exec>("buildQorvexaNative") {
    group = "build"
    description = "Cross-compile Qorvexa's Rust JNI library for Android ABIs."
    workingDir(rootProject.projectDir.resolve("../.."))
    commandLine("bash", "platform/android/build-native.sh")
}
