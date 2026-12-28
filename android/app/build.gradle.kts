plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
    id("org.jetbrains.kotlin.plugin.serialization")
}

android {
    namespace = "com.qqqorange.kingoffocus"
    compileSdk = 35

    defaultConfig {
        applicationId = "com.qqqorange.kingoffocus"
        minSdk = 26
        targetSdk = 35
        versionCode = 51
        versionName = "1.3.0"
    }

    buildTypes {
        release {
            // 1.3.0 起开启 R8 代码压缩 + 资源裁剪（keep 规则见 proguard-rules.pro）。
            // 之前一直是 false，APK 解压后近 59 MB；release 与 debug 行为靠单测与规则兜底。
            isMinifyEnabled = true
            isShrinkResources = true
            // 沿用 debug 签名：老用户手机上装的是 debug 签名的旧版，换别的签名会因签名不一致
            // 装不上去（只能卸载重装，而卸载会清掉配置）。侧载自用场景下的取舍。
            signingConfig = signingConfigs.getByName("debug")
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro",
            )
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions {
        jvmTarget = "17"
    }
    buildFeatures {
        compose = true
        // IShell.aidl 要生成 Java 接口，AGP 8 默认不开
        aidl = true
    }
    packaging {
        resources {
            excludes += "/META-INF/{AL2.0,LGPL2.1}"
        }
    }
}

dependencies {
    implementation("androidx.core:core-ktx:1.13.1")
    implementation("androidx.activity:activity-compose:1.9.3")
    implementation("androidx.lifecycle:lifecycle-runtime-ktx:2.8.7")
    implementation("androidx.lifecycle:lifecycle-service:2.8.7")
    implementation(platform("androidx.compose:compose-bom:2024.10.01"))
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.ui:ui-graphics")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-extended")
    implementation("org.jetbrains.kotlinx:kotlinx-serialization-json:1.7.3")
    // Shizuku：借 ADB 级 shell 权限做"无障碍做不到"的三件事
    // （拉起遮罩不受后台限制、阻止强制停止/卸载、把被关掉的无障碍重新打开）
    implementation("dev.rikka.shizuku:api:13.1.5")
    implementation("dev.rikka.shizuku:provider:13.1.5")
    testImplementation("junit:junit:4.13.2")
    debugImplementation("androidx.compose.ui:ui-tooling")
}
