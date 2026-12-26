plugins { id("com.android.application") }

// Grows with every CI run, so Android sees each build as an update.
val buildNumber = System.getenv("GITHUB_RUN_NUMBER")?.toInt() ?: 1

// tools/build_android.sh places libmain.so and libSDL3.so in src/main/jniLibs/<abi>.
android {
    namespace = "com.puzzlefactory.game"
    compileSdk = 36
    defaultConfig {
        applicationId = "com.puzzlefactory.game"
        minSdk = 26
        targetSdk = 36
        versionCode = buildNumber
        versionName = "0.1.0.$buildNumber"
    }
    signingConfigs {
        // Set PUZZLE_KEYSTORE, PUZZLE_KEYSTORE_PASSWORD and PUZZLE_KEY_ALIAS to sign a store build.
        System.getenv("PUZZLE_KEYSTORE")?.let { path ->
            create("release") {
                storeFile = file(path)
                storePassword = System.getenv("PUZZLE_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("PUZZLE_KEY_ALIAS")
                keyPassword = System.getenv("PUZZLE_KEYSTORE_PASSWORD")
            }
        }
    }
    buildTypes {
        release {
            isMinifyEnabled = false
            // Without a store key the APK is signed with the debug key so it can be sideloaded.
            signingConfig = signingConfigs.findByName("release") ?: signingConfigs.getByName("debug")
        }
    }
    compileOptions { sourceCompatibility = JavaVersion.VERSION_17; targetCompatibility = JavaVersion.VERSION_17 }
    androidResources { localeFilters += listOf("en", "es") }
    lint { abortOnError = false }
}
