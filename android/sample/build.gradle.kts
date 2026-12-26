plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "io.github.cuterui.sample"
    compileSdk = 35
    defaultConfig {
        applicationId = providers.gradleProperty("samplePackage").orElse("io.github.cuterui.sample").get()
        minSdk = 23
        targetSdk = 35
        versionCode = 1
        versionName = "0.1.0"
        manifestPlaceholders["honorAppId"] = providers.gradleProperty("honorAppId").orElse("000000000").get()
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

dependencies {
    implementation(project(":client"))
}
