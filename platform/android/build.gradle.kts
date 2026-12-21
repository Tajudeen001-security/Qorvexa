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
