plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

val nbVersion = (System.getenv("NASBYONI_VERSION") ?: "1.0.0")
val nbCode = nbVersion.split(".").map { it.filter(Char::isDigit).ifEmpty { "0" }.toInt() }
    .let { (it.getOrElse(0) { 1 } * 10000) + (it.getOrElse(1) { 0 } * 100) + it.getOrElse(2) { 0 } }

android {
    namespace = "fr.nasbyoni.app"
    compileSdk = 34

    defaultConfig {
        applicationId = "fr.nasbyoni.app"
        minSdk = 26
        targetSdk = 34
        versionCode = nbCode
        versionName = nbVersion
    }

    val ks = System.getenv("ANDROID_KEYSTORE_FILE")
    val hasKey = ks != null && file(ks).exists()
    signingConfigs {
        // clé de signature fournie par les secrets GitHub (voir android/README.md)
        if (hasKey) {
            create("release") {
                storeFile = file(ks!!)
                storePassword = System.getenv("ANDROID_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("ANDROID_KEY_ALIAS")
                keyPassword = System.getenv("ANDROID_KEY_PASSWORD")
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            // sans clé fournie : clé de debug (l'APK s'installe quand même)
            signingConfig = signingConfigs.getByName(if (hasKey) "release" else "debug")
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions { jvmTarget = "17" }
}

dependencies {
    implementation("androidx.core:core-ktx:1.13.1")
    implementation("androidx.appcompat:appcompat:1.7.0")
    implementation("androidx.webkit:webkit:1.11.0")
    implementation("androidx.swiperefreshlayout:swiperefreshlayout:1.1.0")
    implementation("androidx.work:work-runtime-ktx:2.9.1")
}
