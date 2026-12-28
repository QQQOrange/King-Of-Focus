# ── 本项目 R8/ProGuard keep 规则（1.3.0 起 release 开启压缩与资源裁剪） ──
#
# AGP 会按 AndroidManifest 自动保留四大组件（Activity / Service / Receiver / Provider）
# 及其类名，所以 GuardService、KofAccessibility、ShellService、BootReceiver、
# GuardHeartbeat、GuardJobService、LockActivity、MainActivity 不需要手写。
# 这里只补「靠名字/反射找」的三类：
#   1. kotlinx.serialization 编译器生成的序列化器（Json.decodeFromString 走 Companion.serializer()）
#   2. AIDL 生成的 IShell 接口（Shizuku 用户服务跨进程要用）
#   3. Shizuku SDK 内部（Binder 代理 + 反射）

-keepattributes *Annotation*, InnerClasses, Signature, EnclosingMethod

# 1) kotlinx.serialization：@Serializable 数据类 + 生成的 $$serializer
#    配置 JSON 的字段名就是属性名，字段与 Companion 一并保住，旧配置文件才读得回来。
-keep,includedescriptorclasses class com.qqqorange.kingoffocus.data.**$$serializer { *; }
-keepclassmembers class com.qqqorange.kingoffocus.data.** {
    *** Companion;
    <fields>;
}
-keepclasseswithmembers class com.qqqorange.kingoffocus.data.** {
    kotlinx.serialization.KSerializer serializer(...);
}

# 2) AIDL：IShell 及其 Binder 桩（跨进程按接口全名查找）
-keep class com.qqqorange.kingoffocus.shell.IShell { *; }
-keep class com.qqqorange.kingoffocus.shell.IShell$Stub { *; }
-keep class com.qqqorange.kingoffocus.shell.IShell$Stub$Proxy { *; }

# 3) Shizuku SDK
-keep class moe.shizuku.** { *; }
-dontwarn moe.shizuku.**

# 枚举的 values()/valueOf()：R8 有时会剪掉没人直接调的方法，保留下来最稳
-keepclassmembers enum * {
    public static **[] values();
    public static ** valueOf(java.lang.String);
}
