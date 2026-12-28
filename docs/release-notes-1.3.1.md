# v1.3.1

这一版只动 Android 的界面层：把散在各页的字号、颜色、圆角、间距收进一套设计令牌，
把重复手写的分段选择器 / 勾选框 / 页头 / 页面容器换成共享组件，再逐页重排。
**功能、业务流程、数据展示内容一律未改，没有新增依赖。**

## 一、设计令牌（`ui/Theme.kt`）

- **字号阶梯 `KofType`**：`micro 9 / caption 10 / sub 11 / label 12 / bodySm 13 / body 14 /
  titleSm 15 / title 16 / section 17 / headline 20 / hero 22 / page 24 / metric 26 /
  display 30`，锁屏大数字保留 `34 / 40 / 44 / 46`。原来散落的 7、7.5、8、8.5、9.5、10.5、
  11.5、12.5、13.5 等半号字号全部归整到整数档。
- **间距阶梯 `KofSpace`**（4dp 网格）：`xs 4 / sm 8 / md 12 / lg 16 / xl 24 / xxl 32`，
  另有 `pageH 16 / pageV 12 / gap 12` 三个页面级常量。
- **圆角阶梯 `KofRadius`**：`bar 3 / check 6 / control 10 / panel 12 / card 18 / pill 999`，
  同时接进 `MaterialTheme(shapes = KofShapes)`。
- **补齐 Material3 `colorScheme` 全部角色**：深色 / 浅色两套原来只写了十来个字段，
  其余（`primaryContainer`、`surfaceContainer*`、`error`、`outline`、`inverse*` 等）
  落回 M3 默认紫 / 默认红，个别底条和弹窗会漏出不属于品牌色的颜色。现在两套都显式给全；
  深色 `error` 调亮到 `#FF7B7B`、浅色 `error` 调深到 `#C93030`，保证文字对比度。
- **语义色 `KofColors`**：`success / onSuccess / warning / onWarning` 通过
  `CompositionLocal` 分发明暗两套，页面里不再出现手写的 `Color(0xFF3FBF7F)` 这类常量。
- **锁屏色板 `LockPalette`**：`LockActivity.kt` 里 52 处硬编码颜色全部换成语义名
  （`bg / surface / surfaceDim / surfaceAlt / surfaceHigh / text / textSoft /
  textSecondary / textMuted / textDisabled / placeholder / accent / accentSoft /
  gold / sleep / strict / success / danger`）。锁屏固定深色，不随系统明暗切换。
- **`MaterialTheme(typography = KofTypography, shapes = KofShapes)`**：`Typography` 的
  `displaySmall / headline* / title* / body* / label*` 也按 `KofType` 阶梯对齐，
  M3 组件（`NavigationBarItem` 标签、`AlertDialog` 标题、`DropdownMenuItem` 等）不再各自回默认值。
- **冷启动底色**：`values/colors.xml` 新增 `kof_window_bg = #F6F8FB`，新建
  `values-night/colors.xml` 同名色 `#0B0E11`，`themes.xml` 的 `Theme.Kof`
  `windowBackground` 改用它——浅色模式下原来先闪黑再变亮，现在第一帧就是页面底色。

## 二、共享组件库（`ui/Ui.kt` 重写）

原来同一套控件在 5～9 个页面各写一遍，间距和选中态各不相同。现在统一从 `Ui.kt` 取：

| 组件 | 变化 |
| --- | --- |
| `ScreenColumn`（新增） | 所有整页统一 `fillMaxSize → verticalScroll → padding(pageH 16 / pageV 12)` + `spacedBy(gap 12)`，单层滚动 |
| `BackHeader`（新增） | 二级页与整页顶栏统一：返回热区 48dp、箭头负偏移 12dp 对齐页边、标题 `headline 20 Bold`、右侧 `trailing` 插槽（待处理计数等） |
| `Segmented`（新增） | 分段选择器统一：槽 `surfaceVariant 55%` + 3dp 内边距、选中项 18% 着色 + 60% 描边、最小高 42dp、`KofRadius.control`；支持 `tintOf` 按值着色（完成绿 / 错过红 / 默认主色） |
| `CheckMark`（新增） | 勾选框统一：48dp 热区 + 20dp 方框（6dp 圆角），可分别指定 `tint / onTint`；原来分成 17dp 与 18dp 两套手写实现 |
| `ToggleRow` | 新增 `enabled`；禁用时标题 50% 透明且不再弹「?」 |
| `Panel` | `Card` 改为 `Surface` + 1dp `outlineVariant` 发丝线，内边距 `horizontal 16 / vertical 14` |
| `PageHeader / SectionTitle` | 标题 `letterSpacing -0.3sp`、说明 12sp；`SectionTitle` 去掉自带的 `Spacer(10.dp)`，间距统一交给 `ScreenColumn` |
| `AppSheet / SheetButton / StepBtn` | 内边距 `horizontal 20 / 间距 10`；按钮最小高 48dp；`StepBtn` 圆角对齐 pill、禁用态 45% 透明 |
| `Pill / KV / HLine / EmptyHint / InfoRow` | 字号统一到阶梯（10.5→11）；`HLine` 改 `outlineVariant`；`InfoRow` 值右对齐且保留 8dp 间隔 |

## 三、逐页改造

- **首页（`App.kt`）**：接入 `ScreenColumn`；`GoalReviewCard` 的三选一换成 `Segmented`
  （完成绿 / 半成主色 / 未成红）；`GuardStrip` 圆角 `panel`、最小高 48dp；
  试用按钮补齐 `contentColor`。
- **时段页（`ScheduleScreen.kt`）**：接入 `ScreenColumn`；方案胶囊区、时间轴两侧间距、
  三级字号统一到阶梯。
- **规则页（`RulesScreen.kt`）**：接入 `ScreenColumn` + `PageHeader`；“展示锁机页面”
  换成 `ToggleRow`（只读时禁用）；规则卡片三个按钮等宽 `weight(1f)`、删除按钮颜色
  改走 `outlinedButtonColors(contentColor = error)`；`RuleDialog` 的三选一与“固化”
  换成 `Segmented` / `ToggleRow`。
- **统计页（`StatsScreen.kt`）**：接入 `ScreenColumn`；“自律时段内 / 时段外 / 汇总”
  与视图切换换成 `Segmented`，周期切换单独成行（`‹ 月份 ›` + 回到今天）；
  删除本文件私有的 `Pill` 与重复分段实现；图表分类色板 `PALETTE` 保留。
- **设置页（`SettingsScreen.kt`）**：接入 `ScreenColumn` + `PageHeader`；温和 / 强制、
  限制范围、结束提醒三组二选一 / 四选一换成 `Segmented`，删除手写的 `ModeButton`；
  三个可点整行（分心事件 / 周复盘 / 新手引导）最小高提到 48dp、箭头字号对齐。
- **分心事件（`DistractScreen.kt`）**：接入 `ScreenColumn` + `BackHeader`；
  周 / 月视图、按钮四角选择换成 `Segmented`；条目勾选框换成 `CheckMark`（绿色语义）；
  删除失效的 `scroll` 变量。
- **周复盘（`ReviewScreen.kt`）**：接入 `ScreenColumn` + `BackHeader`；本周 / 上周
  换成 `Segmented`（次要色 tint）。
- **新手引导（`OnboardScreen.kt`）**：接入 `ScreenColumn` 语义的页边距；七天选择、
  应用勾选（`CheckMark`，次要色 tint）、小时胶囊按钮对齐；底部两钮等宽；
  顺手修掉一处 `Loc.p` 嵌套调用。
- **权限页（`PermUi.kt`）**：状态点 / “已授予”颜色改走 `KofColors.success` 与
  `colorScheme.error` / `onSurfaceVariant`；整行可点区域最小高 48dp。
- **应用选择弹窗（`Screens.kt`）**：从固定 360dp 高的居中 `AlertDialog` 改为
  `AppSheet` 底部抽屉 + 搜索框 + `CheckMark` 列表 + 加载更多；空结果给出明确提示。
- **主框架（`MainActivity.kt`）**：`UpdateSection` 的开关换成 `ToggleRow`、新版本卡片
  换成 `Panel`；删除文件里私有的 `SectionTitle / PermRow / Stepper / ModeChoice`
  四个重复小部件；`Tab.Rules` 图标改 `Icons.AutoMirrored.Outlined.List`（消掉弃用警告）。
- **锁屏 / 轻档提示（`LockActivity.kt`）**：52 处颜色换 `LockPalette`，字号 / 圆角走在
  阶梯上；白名单入口最小高 48dp；白名单弹窗、轻档提示页（`PageScreen`）间距对齐；
  去掉一行重复的 KDoc。

## 四、全局归一与沉浸式

- 一次性脚本把全部 Kotlin 文件里的 `fontSize = N.sp` 归整到整数阶梯、
  `RoundedCornerShape(N.dp)` 归一到 `KofRadius.*`；脚本审计结果：
  字号只剩阶梯档位（+ 锁屏大数字 34/40/44/46），散写圆角只剩 `KofShapes` 与一处 `0.dp`，
  `Color(0xFF…)` 只剩主题定义、锁屏色板、图表 12 色板与一处 `#rrggbb` 解析。
- `MainActivity.onCreate` 首行加 `enableEdgeToEdge()`；不走 `Scaffold` 的三个整页
  （分心事件 / 周复盘 / 新手引导）补 `systemBarsPadding()`，内容不再贴状态栏或导航栏。
- 清理改动文件的未使用 import 共 64 条。

## 五、验证

- `gradlew.bat compileDebugKotlin` 0 error、0 新警告
- `python tools/check_all.py --android` 全绿（12 道门禁，含 Android 文案 0 处硬编码、
  Android 单测、界面 harness 1188 条断言）
- `gradlew.bat assembleRelease` 构建通过

## 六、已知事项

- 本版为纯界面重构，**未在真机 / 模拟器上逐页走查**：布局、对比度、触控热区的最终观感
  需在真机上按页面清单过一遍（建议至少覆盖：首页、时段页、规则页、统计页三个视图、
  设置页全部折叠组、分心事件（周 / 月）、周复盘、新手引导、锁屏页与白名单弹窗、
  轻档提示页、应用选择抽屉，深浅两套主题各一次）。
