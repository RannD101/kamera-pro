import java.util.Properties

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

// Versi aplikasi Android, samakan dengan [workspace.package] version di Cargo.toml.
val appVersion = "0.2.1"
val appVersionCode = 3

// Keystore rilis bersifat lokal dan tidak ikut ke repo publik.
// Buat file keystore.properties (sudah di .gitignore) berisi:
//   storeFile=/path/keystore.jks
//   storePassword=...
//   keyAlias=...
//   keyPassword=...
val keyPropsFile = rootProject.file("keystore.properties")
val keyProps = Properties()
val hasReleaseKey = keyPropsFile.exists()
if (hasReleaseKey) {
    keyPropsFile.inputStream().use { keyProps.load(it) }
}

android {
    namespace = "com.rannd.kamerapro"
    compileSdk = 35

    defaultConfig {
        applicationId = "com.rannd.kamerapro"
        minSdk = 24
        targetSdk = 35
        versionCode = appVersionCode
        versionName = appVersion
    }

    signingConfigs {
        if (hasReleaseKey) {
            create("release") {
                storeFile = file(keyProps.getProperty("storeFile"))
                storePassword = keyProps.getProperty("storePassword")
                keyAlias = keyProps.getProperty("keyAlias")
                keyPassword = keyProps.getProperty("keyPassword")
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            isShrinkResources = false
            if (hasReleaseKey) {
                signingConfig = signingConfigs.getByName("release")
            }
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions {
        jvmTarget = "17"
    }
}
