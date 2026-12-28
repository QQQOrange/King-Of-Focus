# v1.3.0

这一版把三端版本号统一成同一个号（**1.3.0**），并把上一版列出的 4 项遗留全部做掉：
Android 每秒 tick 迁出主线程、R8 压缩与网络安全配置、Android 硬编码中文清零、时段页 / 设置页 / 弹窗交互重排。

## 一、三端版本号统一为 1.3.0

以前桌面 `0.1.x`、Android `0.7.x`、浏览器插件 `1.2.x` 各跑各的号，同一个 Release 里三个平台三个数字，
用户和排查问题时都要先换算一次。现在：

- 桌面 `src-tauri/Cargo.toml` / `tauri.conf.json` / `Cargo.lock`：`1.3.0`
- Android `android/app/build.gradle.kts`：`versionName = "1.3.0"`，`versionCode = 51`
- 浏览器插件 `extension/manifest.json`：`1.3.0`
- README 头部版本行同步；`release_meta.py check --require-same` 可强制三端一致

三端比较都是逐段数字比较，`1.3.0 > 0.1.130`、`1.3.0 > 0.7.13`、`1.3.0 > 1.2.5` 均成立，
老版本客户端能正常收到这次更新。

## 二、Android：守护服务每秒 tick 迁出主线程

`GuardService` 原来把每秒一拍的循环挂在 `Looper.getMainLooper()` 上，一拍里要写配置（tmp + fsync）、
落统计、记分心账本、结算质押——存储一慢就和界面抢主线程，轻则掉帧重则 ANR。现在：

- tick 跑在专用 `HandlerThread("kof-guard-tick")` 上，整个状态机单线程、无锁
- 只有「直接 `startActivity` 兜底」这类必须主线程的动作走 `mainHandler`
- `onDestroy` 用 `quitSafely()` 一并收掉排着的延迟任务（260ms 后的锁机页等）
- `StakeStore.settleDue` 先判「到没到结算条件」再读账本，绝大多数拍不再碰磁盘

## 三、Android：R8 压缩 + 默认拒绝明文

- `release` 开启 `isMinifyEnabled` + `isShrinkResources`，新增 `android/app/proguard-rules.pro`
  （kotlinx.serialization、AIDL `IShell`、Shizuku SDK、枚举等 keep 规则）
- 沿用 debug 签名，老用户可直接覆盖安装（换签名会因不一致装不上，卸载重装又会清配置）
- **APK 从 17.93 MB 降到 1.86 MB**（解压约 59 MB → 数 MB），dex 从 8 个减为 1 个
- 新增 `res/xml/network_security_config.xml` 默认 `cleartextTrafficPermitted="false"`，
  移除 `AndroidManifest` 里整包的 `usesCleartextTraffic="true"`：
  - 更新检查走 GitHub https，不受影响；
  - 云同步 WebDAV 走 `HttpRaw.kt` 自写的原始 Socket / SSLSocket，不受该配置约束，局域网 `http://` NAS 照常可用；
  - 唯一变化：更新通道里自定义镜像填 `http://` 会被系统拒绝，必须 `https://`。

## 四、Android：硬编码中文清零（48 → 0）

上一版把 `tools/check_android_i18n.js` 的基线压到 48；这一版把剩下的 48 处全部改成
`Loc.p(en, zh)` / `Loc.t(...)` 并补齐英文译文（Shizuku 申请失败提示、已是最新版本、
星期锁列原因、质押报错、通知文案、时段长提示、设置页降级说明、统计单位、锁机页目标等）。

- 唯一保留的中文是 `KofAccessibility.BLOCK_TITLES` 里用于匹配系统设置页标题的三个词，
  改为 `\u` 转义并加注释说明「故意不走 Loc」（跟着界面语言切就匹配不到中文 ROM）
- 闸门 `BASELINE = 0`（新增一处硬编码中文即红），新增 `--list` 便于列清单
- `LocCoverageTest` 继续守护「每个 `Loc.t` 都有英文」；顺手清掉 3 条词典死条目

## 五、Android：交互重排（时段页 / 设置页 / 弹窗）

- **时段页去掉双层滚动**：原来网格套在 420dp 的小滚动框里、外面页面还能滚，手指落在哪一层全看位置；
  现在网格按 24 小时全高铺开、只保留页面一层滚动，进页仍自动滚到 06:00 附近
- **设置页信息密度分级**：`ToggleRow` 的说明短于 18 字直接显示，长说明收进标题旁的「?」，
  点一下展开 / 再点收起（触控区 48dp），十几条开关不再被大段解释撑成三屏
- **底部抽屉（`Ui.kt` 的 `AppSheet` / `SheetButton`）**：基于 Material3 `ModalBottomSheet`，
  迁移了 5 处表单 / 选择类弹窗——方案重命名、某天操作、套用到已选时段、编辑规则、已保存的报告；
  破坏性确认（清空某天、重置、删除云端备份、强制模式三步确认等）**保留 AlertDialog**，
  居中、小、挡视线反而是优点

## 六、验证

- `python tools/check_all.py --android` 全绿（12 道门禁：Rust 单测、前端 harness 1188 断言、
  国际化覆盖 842/842、前后端接线、模块依赖、Android 文案 0 处、规则匹配 47/47、更新清单 23/23、
  跨设备格式、WebDAV 地址、扩展 E2E 11/11、Android 单测 36 个测试类 / 331 条用例）
- `gradlew.bat testDebugUnitTest assembleRelease` 构建通过；release APK 经 `apksigner verify`
  签名有效（Android Debug 证书，与旧版同证书可覆盖安装）
- 桌面 `cargo build --release` 通过

## 七、已知事项

- R8 产物经过构建、lintVital、签名校验与单测（单测跑在 debug 变体上）验证，**未在真机上做 R8 包回归**；
  如真机遇到 R8 相关问题，可临时把 `build.gradle.kts` 的 `isMinifyEnabled` 改回 `false` 重发。
- `network_security_config` 默认拒绝明文对 WebDAV 无影响（见第三节），但自定义更新镜像必须 https。
