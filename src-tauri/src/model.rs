use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// 更新清单里某一端的最新版本（检查更新时顺手缓存）。
///
/// 关于页要显示「手机端 / 插件现在最新是多少」，但为这个再打一次网络请求不值得：
/// 每次检查更新本来就把整份清单拉下来了，顺手存下三端的版本号即可。
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct PlatformVer {
    pub version: String,
    pub file: String,
    pub url: String,
}

/// 时间段，单位：分钟（0..1440）。end <= start 表示跨夜。
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Slot {
    pub start: u32,
    pub end: u32,
}

impl Default for Slot {
    fn default() -> Self {
        Slot { start: 0, end: 0 }
    }
}

/// 应用条目
/// kind: exe（可执行文件路径） | dir（文件夹内所有 exe） | name（进程名） | title（窗口标题包含）
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct AppEntry {
    pub id: String,
    pub kind: String,
    pub value: String,
    pub label: String,
}

impl Default for AppEntry {
    fn default() -> Self {
        AppEntry {
            id: String::new(),
            kind: "exe".into(),
            value: String::new(),
            label: String::new(),
        }
    }
}

/// 网站条目，pattern 支持 domain / 带路径 / 通配符 *
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct SiteEntry {
    pub id: String,
    pub pattern: String,
    pub label: String,
}

impl Default for SiteEntry {
    fn default() -> Self {
        SiteEntry {
            id: String::new(),
            pattern: String::new(),
            label: String::new(),
        }
    }
}

/// 锁定信息：防止自己在生效期间随手关掉规则
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Lock {
    /// none | timer | password | text
    pub kind: String,
    /// timer 模式的解锁时间点（unix 秒）
    pub until: i64,
    pub password: String,
    /// text 模式需要抄写的字符数
    pub chars: u32,
}

impl Default for Lock {
    fn default() -> Self {
        Lock {
            kind: "none".into(),
            until: 0,
            password: String::new(),
            chars: 20,
        }
    }
}

/// 休息（番茄）配置
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct BreakCfg {
    /// none | pomodoro
    pub kind: String,
    pub work_min: u32,
    pub break_min: u32,
}

impl Default for BreakCfg {
    fn default() -> Self {
        BreakCfg {
            kind: "none".into(),
            work_min: 25,
            break_min: 5,
        }
    }
}

/// 积分账户
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Points {
    pub balance: i64,
    pub total_earned: i64,
    /// 用积分强行解锁**自律固化**的截止时间
    pub unlock_until: i64,
    /// 用积分强行解锁**睡眠时段**的截止时间
    ///
    /// 以前两者共用 `unlock_until`：花积分买断睡眠时段会顺手把自律固化也解除，
    /// 反过来解锁固化也会让睡眠锁失效（两套定价、互不相干的开关）。
    /// 拆开之后各读各的；老配置没有这个字段时按"没解锁"处理。
    #[serde(default)]
    pub sleep_unlock_until: i64,
    pub unlock_count_today: u32,
    pub day: String,
}

impl Default for Points {
    fn default() -> Self {
        Points {
            balance: 0,
            total_earned: 0,
            unlock_until: 0,
            sleep_unlock_until: 0,
            unlock_count_today: 0,
            day: String::new(),
        }
    }
}

/// 一条自律规则。
///
/// `mode` 决定这条规则怎么生效：
///   · `blacklist`（自律规则）：名单里的软件 / 网站被拦下，其余放行
///   · `whitelist`（白名单）：只有名单里的能用，其余全拦
///   · `both`（自律规则与白名单同时生效）：名单里的照样拦，同时「例外」作为白名单放行
///     —— 拦截判定与 blacklist 一致，区别在于它显式声明了"这条规则同时挂了白名单"
///       （也就是必须有例外条目才有意义），列表里会用不同的徽标标出来。
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Rule {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    /// blacklist（这些不能开） | whitelist（只能开这些） | both（两者同时生效）
    pub mode: String,
    pub apps: Vec<AppEntry>,
    pub sites: Vec<SiteEntry>,
    /// 网站例外，优先级高于 sites
    pub exceptions: Vec<String>,
    /// 7 天时段，索引 0 = 周一；7 天全空 = 全天生效
    pub schedule: Vec<Vec<Slot>>,
    pub lock: Lock,
    pub color: String,
    /// 仅强制模式生效：白名单里也不会被拦截的进程（用户自定义保护）
    pub extra_protected: Vec<String>,
    /// 休息（番茄）设置
    pub brk: BreakCfg,
    /// 硬核锁定：生效期间不能退出程序、不能改设置、任务管理器会被关掉
    pub hard: bool,
    /// 进入自律时间时自动打开的应用 / 网页（含排列顺序与窗口形式）
    #[serde(default)]
    pub autolaunch: AutoLaunchCfg,
}

/// 「进入自律时间时自动打开」的一组目标。
///
/// 触发点不是"开机"，而是**每一个专注段的开始**：
/// 一个长自律时段里会有多个专注段 + 休息段，每次休息结束回到专注，
/// 都重新对齐一次（已开着的切到前面，没开的才启动）。
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct AutoLaunchCfg {
    /// 独立开关，默认关：这功能会自己拉窗口，不该在用户没同意时生效
    pub enabled: bool,
    /// **数组顺序就是桌面上从左到右的排列顺序**
    pub items: Vec<LaunchItem>,
}

impl Default for AutoLaunchCfg {
    fn default() -> Self {
        AutoLaunchCfg { enabled: false, items: Vec::new() }
    }
}

/// 要打开的一项（软件或网页）
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct LaunchItem {
    pub id: String,
    /// app = 可执行文件（可带参数）| url = 网页地址
    pub kind: String,
    /// app = exe 全路径；url = http(s) 地址
    pub target: String,
    /// 启动参数（只有 app 用得到，支持双引号）
    pub args: String,
    /// 打开后窗口怎么摆：normal（窗口化）| max（最大化）| min（最小化）
    pub window: String,
    /// url 用哪个浏览器打开（exe 名，空 = 系统默认浏览器）
    pub browser: String,
}

impl Default for LaunchItem {
    fn default() -> Self {
        LaunchItem {
            id: String::new(),
            kind: "app".into(),
            target: String::new(),
            args: String::new(),
            window: "normal".into(),
            browser: String::new(),
        }
    }
}

impl LaunchItem {
    pub fn is_url(&self) -> bool {
        self.kind == "url"
    }
    /// 归一化后的窗口形式（非法值一律退回窗口化）
    pub fn win_mode(&self) -> &'static str {
        match self.window.as_str() {
            "max" => "max",
            "min" => "min",
            _ => "normal",
        }
    }
}

/// 休息结束时的「收尾」：把休息里打开的黑名单应用按选定方式处理。
///
/// 为什么需要它：休息段里自律规则整体放行，用户会顺手把抖音 / 游戏 / B 站
/// 开起来；休息一结束，这些窗口还在那儿。直接全部强杀太粗暴（可能丢东西），
/// 但不管又等于休息把自律撕开一个口子。于是给两种收尾方式，让用户自己选。
///
/// 作用对象是**进程**（与拦截判定同源：黑名单命中的、白名单外且非保护的）：
///   · 柔和（soft）：最小化窗口，并把**确实在播放**的媒体暂停；学习期间它被
///     "停放"着——不再被反复强杀，但用户一旦点开（还原窗口）就立刻按常规拦截。
///   · 强制（hard）：直接关闭（先 WM_CLOSE，不退出再由常规拦截兜底强杀）。
///
/// 网页不在这里处理：外部进程只能看到浏览器窗口，看不到标签页，
/// 按窗口标题猜会把整个浏览器连坐。网页由浏览器插件按标签页精确处理
/// （见 `siteCloseBrowser`）。
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct SweepCfg {
    /// 总开关。关掉 = 休息里开的应用就一直留着，直到用户自己关。
    pub enabled: bool,
    /// soft = 最小化（默认，可恢复）| hard = 直接关闭
    pub mode: String,
    /// 柔和模式下，是否把"确实在播放"的媒体暂停（强制模式下应用被关掉，无需此项）
    pub pause_media: bool,
}

impl Default for SweepCfg {
    fn default() -> Self {
        // 默认：开 + 柔和 + 暂停媒体。
        // 为什么默认柔和而不是强制：这是一个"收尾"动作，最小化是可撤销的；
        // 想彻底关掉的人只要切一下模式，而默认就把人东西关掉是不可接受的。
        SweepCfg {
            enabled: true,
            mode: "soft".into(),
            pause_media: true,
        }
    }
}

impl SweepCfg {
    /// 归一化后的模式（非法值一律按柔和处理，不会意外升级成关闭）
    pub fn mode_norm(&self) -> &'static str {
        if self.mode == "hard" {
            "hard"
        } else {
            "soft"
        }
    }
}

impl Default for Rule {
    fn default() -> Self {
        Rule {
            id: String::new(),
            name: "新自律规则".into(),
            enabled: false,
            mode: "blacklist".into(),
            apps: vec![],
            sites: vec![],
            exceptions: vec![],
            schedule: vec![vec![]; 7],
            lock: Lock::default(),
            color: "#ff9f43".into(),
            extra_protected: vec![],
            brk: BreakCfg::default(),
            hard: true,
            autolaunch: AutoLaunchCfg::default(),
        }
    }
}

/// 兼容旧配置：hotkey 曾是 bool（true = 用默认组合，false = 关闭）
fn de_hotkey<'de, D>(d: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::Deserialize;
    let v = serde_json::Value::deserialize(d)?;
    Ok(match v {
        serde_json::Value::String(s) => s,
        serde_json::Value::Bool(true) => "Ctrl+Alt+K".to_string(),
        serde_json::Value::Bool(false) => String::new(),
        _ => "Ctrl+Alt+K".to_string(),
    })
}

/// 专注遮罩配置
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct MaskCfg {
    /// 遮罩不透明度 0-100
    pub opacity: u8,
    /// 跟随当前最上层窗口（遮罩焦点自动跟着前台窗口）
    pub follow: bool,
    /// 是否屏蔽鼠标点击（遮罩吃掉点击，防止手滑去点别的窗口）
    pub block_click: bool,
    /// 上次使用的目标窗口
    pub target_pid: u32,
    pub target_title: String,
    /// 全局快捷键，如 "Ctrl+Alt+K"；空串 = 不注册
    /// （旧版本这里是 bool，老配置要能平滑读进来）
    #[serde(deserialize_with = "de_hotkey")]
    pub hotkey: String,
    pub hotkey_label: String,
    /// 遮罩跟随自律模式：自律生效时就开，自律结束就关
    pub follow_schedule: bool,
    /// 媒体管控：遮罩生效时自动暂停「被盖住/非前台」窗口的媒体播放，
    /// 窗口回到前台/呈现状态时恢复。默认关，避免误伤正在听歌的后台播放。
    pub media_pause: bool,
    /// 【已废弃】旧版"进入指定应用自动开遮罩"，仅保留字段以兼容老配置
    pub auto: bool,
    pub auto_apps: Vec<String>,
}

impl Default for MaskCfg {
    fn default() -> Self {
        MaskCfg {
            opacity: 88,
            follow: true,
            block_click: true,
            target_pid: 0,
            target_title: String::new(),
            hotkey: "Ctrl+Alt+K".into(),
            hotkey_label: "Ctrl+Alt+K".into(),
            // 默认开：分心事件模块要求「自律时段一开始就盖上遮罩」，
            // 否则记录按钮所在的那层根本没出现。老配置里有这个字段，不受影响。
            follow_schedule: true,
            media_pause: false,
            auto: false,
            auto_apps: vec![],
        }
    }
}

/// 一个 1 小时时段的计划（0-24 点共 24 段）
///
/// 语义和"规则里的番茄"完全一致：`work` 分钟专注 + `brk` 分钟休息循环。
/// 区别只是粒度——这里是"每小时一段"，所以一段里最多一次专注 + 一次休息。
///
/// `from` / `to` 是这一小时的**选中窗口起止分钟**（`[from, to)`）：
/// 默认 `0..60`（整小时全选），右键菜单里可以改成"第 15 分钟到第 45 分钟"，
/// 实现比"整小时"更细的时段边界。只有连续段的首/尾小时会用到非默认值，
/// 中间小时永远是 `0..60`（否则渲染上会出现选中区里的空洞）。
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct HourPlan {
    /// 这一段算不算"自律模式生效"
    pub on: bool,
    /// 专注时长（分钟）。0 或 60 都表示整段不休息
    pub work: u32,
    /// 休息时长（分钟）。0 = 不休息
    pub brk: u32,
    /// 选中窗口在这一小时里的起始分钟（0–59）
    #[serde(default)]
    pub from: u32,
    /// 选中窗口在这一小时里的结束分钟（1–60，60 = 到整点）
    #[serde(default = "hour_end")]
    pub to: u32,
    /// 段标识：同一次设置写上来的连续小时共用一个 id。
    ///
    /// 为什么需要它：`on` + `from/to` 只能表达"这一小时选没选"，
    /// 表达不了"这两段是**两段**"。于是两个独立时段只要时间上贴合，
    /// 就会被当成一整段合并——用户明确说过这是 bug。
    /// 有 id 之后，"相邻"不再等于"同一段"；空 id 是老配置，退回旧的连续合并。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub seg: String,
    /// 这一小时里的**多个**窗口。
    ///
    /// 上面那组 `on/from/to/seg` 只能表达"一小时一个窗口"，
    /// 于是 09:00–09:30 和 09:30–10:00 这种**同一小时里的两段**无解：
    /// 第二段会把第一段撑成整小时，两段并成一段（用户报的 bug）。
    ///
    /// 非空时**以这里为准**；为空时退回上面那组单窗口字段（老配置 / 单段）。
    /// 这样"一小时两段"只是多开一个数组元素，不需要再动判定与渲染的根结构。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wins: Vec<HourWin>,
}

/// 一小时里的一个窗口（分钟，左闭右开；`to = 60` 表示到整点）
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct HourWin {
    pub from: u32,
    pub to: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub seg: String,
}

impl HourPlan {
    /// 这一小时里所有生效的窗口（统一出口：`wins` 优先，否则旧单窗口）
    pub fn windows(&self) -> Vec<HourWin> {
        if !self.on {
            return Vec::new();
        }
        if !self.wins.is_empty() {
            return self
                .wins
                .iter()
                .filter(|w| w.to > w.from)
                .cloned()
                .collect();
        }
        let to = if self.to == 0 { 60 } else { self.to };
        if to <= self.from {
            return Vec::new();
        }
        vec![HourWin {
            from: self.from,
            to,
            seg: self.seg.clone(),
        }]
    }
}

/// `to` 的 serde 默认值：整点结束（旧配置没有这个字段时不能变成 0，
/// 否则整个小时都会被当成"没选中"）
fn hour_end() -> u32 {
    60
}

impl Default for HourPlan {
    fn default() -> Self {
        HourPlan { on: false, work: 50, brk: 10, from: 0, to: 60, seg: String::new(), wins: Vec::new() }
    }
}

/// 第一套方案的固定 id（旧配置迁移、默认配置都用它）
pub const DEFAULT_CLOCK_PROFILE_ID: &str = "p1";
/// 最多同时保存几套「星期时段」方案（防止误点「新建」堆出上百套）
pub const MAX_CLOCK_PROFILES: usize = 12;

/// 一套「星期时段」方案：7 天 × 24 小时。
///
/// 「自律时段」可以同时存多套方案（工作日强化 / 周末轻松 / 假期……），
/// 同一时刻只有 `ClockCfg::active` 指向的那一套在生效——
/// 换排班不必把原来那张表擦掉重画，切回来就能用。
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ClockProfile {
    /// 稳定 id：前端增删改、切换生效方案都靠它定位
    pub id: String,
    /// 显示名（只用于区分，不参与判定）
    pub name: String,
    /// 7 天 × 24 小时；`days[weekday][hour]`，weekday 0=周一 … 6=周日
    pub days: Vec<Vec<HourPlan>>,
    /// 这套方案的通用默认时长：新框选 / 单击选中的时段沿用这套「专注 / 休息」，
    /// 右键菜单应用时也可以顺手把它更新掉（一处设置，处处沿用）
    pub def_work: u32,
    pub def_brk: u32,
    /// 每小时**累计休息上限**（分钟，0 = 不限）。
    ///
    /// 「专注 25 + 休息 5」一小时跑两轮、休息合计 10 分钟；上限设成 6 分钟时，
    /// 第二轮只给 1 分钟、之后直接跳过休息（继续保持专注/锁机）。
    /// 上限小于单次休息时，每次休息都被截到这个上限。
    ///
    /// 判定在 `clock::phase_at`，与手机端 `ScheduleEngine.phase` 是同一份算法。
    ///
    /// **不省略 0**：跨设备文档要与手机端逐字段对齐（`portable::shape` 拿它当签名），
    /// 省略会让"这里没有上限"和"这个键不存在"长得不一样，另一端就分不清了。
    #[serde(default)]
    pub def_cap: u32,
    /// 这套时段生效时，启用**哪些**自律规则（`Rule::id` 列表）。
    ///
    /// 空 = 全部（老配置没有这个字段，语义必须保持原样：所有已启用自律规则都生效）。
    /// 非空 = 只启用列出的那几条，其余条目即使开着也不参与拦截。
    ///
    /// 为什么要这个：自律规则可以有"工作 / 娱乐 / 深夜"好几组，
    /// 而「自律时段」又能存好几套（工作日 / 周末 / 假期）。
    /// 「周末那套只该管娱乐，不该管工作软件」这种要求，
    /// 靠一个全局开关是表达不出来的，必须让每套时段各自挑分组。
    #[serde(default)]
    pub bound: Vec<String>,
}

impl Default for ClockProfile {
    fn default() -> Self {
        ClockProfile {
            id: DEFAULT_CLOCK_PROFILE_ID.into(),
            name: "默认时段".into(),
            days: vec![vec![HourPlan::default(); 24]; 7],
            def_work: 50,
            def_cap: 0,
            def_brk: 10,
            bound: Vec::new(),
        }
    }
}

impl ClockProfile {
    /// 一周里选中了多少个小时段
    pub fn count_on(&self) -> usize {
        self.days.iter().flatten().filter(|h| h.on).count()
    }

    /// 一个时段都没选
    pub fn is_empty(&self) -> bool {
        self.days.iter().flatten().all(|h| !h.on)
    }
}

/// 「自律模式生效时间段」：多套方案，每套都是"把一周切成 7 天、每天再切成 24 段"。
///
/// `profiles` 存所有方案，`active` 指向当前生效的那一套。
/// `days` / `hours` / `def_work` / `def_brk` 是旧版"只有一套方案"时摊在
/// ClockCfg 上的字段，只用于一次性迁移：加载时若 `profiles` 为空，会把它们
/// 搬进第一套方案并清空，之后不再参与任何逻辑。
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ClockCfg {
    pub enabled: bool,
    /// 时段内让所有「已启用」的规则立刻生效（忽略各规则自己的时段）
    #[serde(default = "default_true")]
    pub apply_rules: bool,
    /// 选中时段的最小粒度（分钟）：10 或 15。
    ///
    /// 只影响**怎么画、怎么点**，不影响判定：判定永远按 `from`/`to`
    /// 的绝对分钟数走，所以把 15 改成 10 不会让已排好的时段失效——
    /// 原来卡在 :00 / :15 / :30 / :45 的边界，在新粒度下依然对得上。
    #[serde(default = "default_clock_granularity")]
    pub granularity: u32,
    /// 所有「星期时段」方案
    #[serde(default)]
    pub profiles: Vec<ClockProfile>,
    /// 当前生效的方案 id；空 / 找不到 → 退回第一套
    #[serde(default)]
    pub active: String,
    /// 旧字段：单套方案的 7×24。仅用于一次性迁移，迁移后清空
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub days: Vec<Vec<HourPlan>>,
    /// 旧字段：全周共用的 24 段。仅用于一次性迁移，迁移后清空
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hours: Vec<HourPlan>,
    /// 旧字段：通用默认时长（已搬到每套方案里）
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub def_work: u32,
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub def_brk: u32,
    /// 完整图表只看这一段时间（分钟，0..1440，整点对齐）。
    ///
    /// 只影响**怎么画**，不影响判定：范围外的时段照样生效，只是不出现在图上。
    /// 默认 0 / 1440 = 全天（0:00–23:59）。
    #[serde(default)]
    pub view_from: u32,
    #[serde(default = "default_view_to")]
    pub view_to: u32,
    /// 「完整展示」：整张图表一次铺满可视区（行高自动压缩），不用上下滚动。
    ///
    /// 纯展示参数：关掉只是回到固定行高 + 滚动条，判定和排班一个字都不变。
    /// 默认开——大部分人不需要"滚着看一天的排班"。
    #[serde(default = "default_true")]
    pub fit_all: bool,
}

/// 图表默认显示到当天最后一分钟（24:00）
fn default_view_to() -> u32 {
    1440
}

fn default_true() -> bool { true }

/// 粒度默认 15 分钟（与历史行为一致）
fn default_clock_granularity() -> u32 {
    15
}
fn is_zero_u32(v: &u32) -> bool { *v == 0 }

impl ClockCfg {
    /// 夹到 10 / 15 的合法粒度。任何非法值（0、37、被手改的配置）都退回 15。
    pub fn step(&self) -> u32 {
        match self.granularity {
            10 => 10,
            _ => 15,
        }
    }

    /// 当前生效的那套方案（`active` 找不到时退回第一套）
    pub fn active_profile(&self) -> Option<&ClockProfile> {
        if let Some(p) = self.profiles.iter().find(|p| p.id == self.active) {
            return Some(p);
        }
        self.profiles.first()
    }

    /// 当前生效方案的一周排班表
    pub fn active_days(&self) -> Option<&Vec<Vec<HourPlan>>> {
        self.active_profile().map(|p| &p.days)
    }

    /// 用一套 7×24 的排班表构造配置（旧配置迁移与测试用）
    pub fn with_days(enabled: bool, days: Vec<Vec<HourPlan>>) -> Self {
        let mut c = ClockCfg::default();
        c.enabled = enabled;
        if let Some(p) = c.profiles.first_mut() {
            p.days = days;
        }
        c
    }
}

impl Default for ClockCfg {
    fn default() -> Self {
        let p = ClockProfile::default();
        ClockCfg {
            enabled: false,
            apply_rules: true,
            granularity: default_clock_granularity(),
            active: p.id.clone(),
            profiles: vec![p],
            days: Vec::new(),
            hours: Vec::new(),
            def_work: 0,
            def_brk: 0,
            view_from: 0,
            view_to: 1440,
            fit_all: true,
        }
    }
}

/// 备份配置
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct BackupCfg {
    /// 备份密码；留空则用 Windows DPAPI 加密（跟本机账户走）
    pub password: String,
    /// 打开软件时顺手做一次本地备份
    pub auto_on_start: bool,
}

impl Default for BackupCfg {
    fn default() -> Self {
        BackupCfg {
            password: String::new(),
            auto_on_start: false,
        }
    }
}

/// 提醒设置
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct NotifyCfg {
    pub enabled: bool,
    /// 学习结束前多少分钟提醒（0 = 不提醒，上限 120）
    pub work_before: u32,
    /// 休息结束前多少分钟提醒
    pub break_before: u32,
    /// 休息提醒可以单独关掉
    pub break_notify: bool,
    /// 提醒时是否把主窗口拉到前台
    pub focus_window: bool,
}

impl Default for NotifyCfg {
    fn default() -> Self {
        NotifyCfg {
            enabled: true,
            work_before: 5,
            break_before: 2,
            break_notify: true,
            focus_window: false,
        }
    }
}

/// 浏览器巡检与自律时段守护
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct BrowserGuardCfg {
    /// 自律时段里发现浏览器没装插件 / 插件被停用 → 自动关闭
    pub enabled: bool,
    /// 关闭前弹一张提示卡（告诉用户为什么、还有几秒）
    pub notify: bool,
    /// 宽限毫秒：从"看到浏览器"到"真的关"之间留给用户的反应时间（不超过 5 秒硬约束）
    pub grace_ms: u32,
    /// 启动时是否自动探测已安装的浏览器
    pub detect_on_start: bool,
}

impl Default for BrowserGuardCfg {
    fn default() -> Self {
        BrowserGuardCfg {
            enabled: true,
            notify: true,
            grace_ms: 1200,
            detect_on_start: true,
        }
    }
}

/// 桌面悬浮 HUD
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct HudCfg {
    pub enabled: bool,
    /// 励志短语多久换一次（分钟）
    pub quote_minutes: u32,
    /// 距屏幕边缘的距离（按所选角落取水平/垂直边）
    pub offset_x: i32,
    pub offset_y: i32,
    /// 停靠角：`tr` 右上（默认）/ `tl` 左上 / `br` 右下 / `bl` 左下。
    ///
    /// 为什么要可选：HUD 是置顶小窗，固定放右上会压住很多人"右上角放工具栏/调试面板"
    /// 的工作区。四角可换 + 边距可调，才能真的避开各自的主要专注内容。
    #[serde(default = "default_hud_corner")]
    pub corner: String,
    /// 不透明度（30–100）。太低看不清，太高挡内容，默认 92。
    #[serde(default = "default_hud_opacity")]
    pub opacity: u32,
}

fn default_hud_corner() -> String {
    "tr".into()
}

fn default_hud_opacity() -> u32 {
    92
}

impl HudCfg {
    /// 归一化后的角：只认四个合法值，其它一律按右上处理。
    pub fn corner_norm(&self) -> &'static str {
        match self.corner.as_str() {
            "tl" => "tl",
            "br" => "br",
            "bl" => "bl",
            _ => "tr",
        }
    }

    /// 夹到 30–100 的不透明度
    pub fn opacity_pct(&self) -> u32 {
        self.opacity.clamp(30, 100)
    }
}

impl Default for HudCfg {
    fn default() -> Self {
        HudCfg {
            enabled: true,
            quote_minutes: 60,
            offset_x: 20,
            offset_y: 20,
            corner: default_hud_corner(),
            opacity: default_hud_opacity(),
        }
    }
}

/// 一天的统计摘要里的一个应用
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct PeerApp {
    pub name: String,
    pub secs: u64,
}

/// 一天的统计摘要。
///
/// 只有四个数字：用了多少、其中自律时段多少、用得最多的三个应用。
/// **故意不带逐应用逐小时的原始数据**：两端的存储结构不同（桌面是 acc/hours/spans，
/// 手机是 24 小时桶），原样互传没人能解析；而摘要两边都能算出来、文件也小
/// （30 天大约 3 KB），最重要的是——它天然不会重复计数。
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct PeerDay {
    pub day: String,
    pub total: u64,
    pub on: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub top: Vec<PeerApp>,
}

/// 另一台设备的统计摘要（随备份/云同步带过来）。
///
/// 存的是**对方**的数据，不并入本机统计：手机的使用时长和电脑的使用时长是两回事，
/// 加在一起只会得到一个没意义的数字。界面上单独一行展示。
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct PeerStats {
    pub schema: u32,
    /// android | desktop
    pub source: String,
    pub device: String,
    /// 这份摘要的生成时间（用来判断新旧，避免拿旧摘要覆盖新摘要）
    pub at: i64,
    pub days: Vec<PeerDay>,
}

impl PeerStats {
    pub fn is_empty(&self) -> bool {
        self.days.is_empty()
    }

    /// 最近 [n] 天的合计（界面上"另一台设备最近 7 天"就靠它）
    pub fn last_days(&self, n: usize) -> (u64, u64) {
        let mut d: Vec<&PeerDay> = self.days.iter().collect();
        d.sort_by(|a, b| b.day.cmp(&a.day));
        let take = d.into_iter().take(n);
        let mut total = 0u64;
        let mut on = 0u64;
        for x in take {
            total += x.total;
            on += x.on;
        }
        (total, on)
    }
}

/// 默认 WebDAV 目录（**手机端必须是同一个字符串**，见 Android `CloudSync.DEFAULT_URL`）。
///
/// 为什么要有默认值：以前这个地址只出现在输入框的 placeholder 里（灰色示例文字），
/// 配置里的 `url` 一直是空串。用户看到"地址已经填好了"，一保存/一同步却报
/// "还没有填写 WebDAV 地址"——那句 placeholder 骗了他。
///
/// 目录要自动创建（`net::ensure_dir` 会 MKCOL），所以这里可以带子目录。
pub const DEFAULT_SYNC_URL: &str = "https://dav.jianguoyun.com/dav/KingOfFocus/";

/// WebDAV 云同步配置
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct SyncCfg {
    pub enabled: bool,
    /// WebDAV 目录地址，例如 https://dav.jianguoyun.com/dav/KingOfFocus/
    pub url: String,
    pub username: String,
    pub password: String,
    pub auto: bool,
    pub auto_minutes: u32,
    pub remote_file: String,
    pub device: String,
    pub last_sync: i64,
    pub last_error: String,
    pub last_result: String,
}

impl Default for SyncCfg {
    fn default() -> Self {
        SyncCfg {
            enabled: false,
            url: DEFAULT_SYNC_URL.to_string(),
            username: String::new(),
            password: String::new(),
            auto: true,
            auto_minutes: 30,
            remote_file: "king-of-focus.json".into(),
            device: std::env::var("COMPUTERNAME").unwrap_or_else(|_| "我的电脑".into()),
            last_sync: 0,
            last_error: String::new(),
            last_result: String::new(),
        }
    }
}

/// 自动更新配置
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct UpdateCfg {
    pub enabled: bool,
    pub repo: String,
    /// GitHub 个人访问令牌（用于提升 API 额度），界面上只显示掩码
    pub token: String,
    /// 用户选择"跳过"的版本号
    pub skipped_version: String,
    pub last_check: i64,
    /// 上次检查更新时清单里的三端版本（platforms 那一节），关于页直接读它
    pub platforms: std::collections::BTreeMap<String, PlatformVer>,
}

impl Default for UpdateCfg {
    fn default() -> Self {
        UpdateCfg {
            enabled: true,
            repo: crate::version::REPO_NAME.into(),
            token: String::new(),
            skipped_version: String::new(),
            last_check: 0,
            platforms: Default::default(),
        }
    }
}

/// 分心事件（就地记录 + 事后处理）
///
/// 为什么这些参数要放在设置里：每个人的"欠账耐心"完全不同——
/// 有人希望两小时催一次，有人只想在时段结束时看一眼；间隔太密会变成新的打扰，
/// 太疏又等于没提醒。所以间隔、上限天数、按钮位置都交给用户。
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct DistractCfg {
    /// 模块总开关（关掉后 HUD 上不出现按钮，也不再提醒；已记下的条目仍在）
    pub enabled: bool,
    /// HUD "记一笔"按钮的位置：tl / tr / bl / br（默认左上角）
    pub button_corner: String,
    /// 未完成项的重复提醒间隔（分钟）。0 = 只在时段结束时提醒一次
    pub remind_minutes: i64,
    /// 超过这么多天的未完成项不再提醒（1–90）
    pub remind_max_days: i64,
}

impl Default for DistractCfg {
    fn default() -> Self {
        DistractCfg {
            enabled: true,
            button_corner: "tl".into(),
            // 两小时：够长，不至于在同一个专注段里反复打扰；够短，当天想得起来
            remind_minutes: 120,
            remind_max_days: 7,
        }
    }
}

impl DistractCfg {
    /// 夹到合法范围：手改配置文件、老版本缺字段都不会让提醒变成"每 5 秒一次"
    pub fn sanitized(&self) -> DistractCfg {
        let mut c = self.clone();
        if !matches!(c.button_corner.as_str(), "tl" | "tr" | "bl" | "br") {
            c.button_corner = "tl".into();
        }
        c.remind_minutes = c.remind_minutes.clamp(0, 60 * 24 * 30);
        c.remind_max_days = c.remind_max_days.clamp(1, 90);
        c
    }
}

/// 使用时长统计配置
#[derive(Serialize, Deserialize, Clone, Debug)]#[serde(rename_all = "camelCase", default)]
pub struct StatsCfg {
    pub enabled: bool,
    /// 无操作超过 60 秒是否仍计入（默认不计）
    pub count_idle: bool,
    pub auto_daily: bool,
    pub auto_weekly: bool,
    pub auto_monthly: bool,
    pub auto_yearly: bool,
    /// 每 N 天生成一次报告，0 = 关闭
    pub custom_days: u32,
    /// 自定义周期的起始锚点 yyyy-mm-dd
    pub custom_anchor: String,
    /// 原始数据保留天数
    pub retention_days: u32,
}

impl Default for StatsCfg {
    fn default() -> Self {
        StatsCfg {
            enabled: true,
            count_idle: false,
            auto_daily: true,
            auto_weekly: true,
            auto_monthly: true,
            auto_yearly: true,
            custom_days: 0,
            custom_anchor: String::new(),
            retention_days: 400,
        }
    }
}

/// 睡眠管理
///
/// 和「自律时段」是两件事，不要混：
///   · 自律时段 = 白天里"什么时候不许玩"（拦软件 / 网页、开遮罩）
///   · 睡眠时段 = 夜里"这台机器该关着了"（全屏锁定 + 倒计时关机）
///
/// 判定口径：只要**当前时刻落在睡眠时段内**，就进入锁定状态并开始倒计时；
/// 倒计时归零 → 自动关机。唯一例外是用积分解锁（买断一段时间）。
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct SleepCfg {
    pub enabled: bool,
    /// 睡眠时段起点（分钟 0..1440）
    pub from: u32,
    /// 睡眠时段终点（分钟 0..1440）。`to <= from` 表示跨夜（23:00 → 07:00）
    pub to: u32,
    /// 落在睡眠时段里之后，多少分钟内关机（1..120，默认 10）
    pub countdown_min: u32,
    /// 到点是否真的执行关机。关 = 只锁定，不关机（想自己关的时候用）
    pub shutdown: bool,
    /// 睡眠时段内是否全屏锁定（限制其它功能）
    pub lock_screen: bool,
    /// 积分解锁一次买多少分钟（5..240）
    pub unlock_min: u32,
    /// 积分解锁的价格基数：每分钟多少分。0 = 这段睡眠不许用积分解锁
    pub unlock_price: i64,
    /// 多段睡眠时段。
    ///
    /// 为空时退回"上面那套 from / to / countdownMin / shutdown / lockScreen / wake"
    /// 合成的**单段**语义——老配置一个字都不用改，行为完全不变。
    /// 非空时以这里为准，上面那组字段退化成"新建一段时的默认值"。
    ///
    /// 为什么要多段：一个 from/to 表达不了"午睡 13:00–14:00 + 夜间 23:00–07:00"，
    /// 而这两段该锁屏的强度、该不该关机、结束后该开什么程序往往完全不同。
    #[serde(default)]
    pub windows: Vec<SleepWindow>,
}

/// 一个睡眠时段（多段模式下的一项）。
///
/// 判定口径与旧单段一致：左闭右开、支持跨夜；额外多一个"只在哪几天生效"。
/// 跨夜 + 星期要小心：23:00–07:00 标周一时，指的是"周一 23:00 到周二 07:00"，
/// 所以 02:00 那半边要用**昨天**的星期去比（见 `covers`）。
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct SleepWindow {
    /// 稳定 id（前端生成；空则由 sanitize 补）
    pub id: String,
    pub from: u32,
    pub to: u32,
    /// 只在哪几天生效：0=周一 … 6=周日。**空 = 每天**
    #[serde(default)]
    pub days: Vec<u8>,
    /// 显式的周期模式：`everyday` / `workdays` / `custom`，空 = 老数据（按 days 投影）。
    ///
    /// 为什么必须显式存：只要靠 days 投影，用户在「指定」里勾了周一到周五，
    /// 集合恰好等于工作日，界面就会跳成「仅工作日」，再点「指定」又立刻弹回去，
    /// 看起来像"点不动"。模式和集合是两件事，得分开存。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mode: String,
    pub enabled: bool,
    /// 这一段内是否全屏锁定
    pub lock_screen: bool,
    /// 这一段到点是否真的关机
    pub shutdown: bool,
    /// 这一段落在里面之后多少分钟内关机
    pub countdown_min: u32,
}

impl Default for SleepWindow {
    fn default() -> Self {
        SleepWindow {
            id: String::new(),
            from: 23 * 60,
            to: 7 * 60,
            days: Vec::new(),
            mode: "everyday".into(),
            enabled: true,
            lock_screen: true,
            shutdown: true,
            countdown_min: 10,
        }
    }
}

impl SleepWindow {
    /// 起止相同 = 空时段（不能理解成 24 小时，否则半夜开机就被关机）
    pub fn is_empty(&self) -> bool {
        self.from == self.to
    }

    /// 这一段在 `weekday`（0=周一）的 `min` 分钟是否生效。
    pub fn covers(&self, min: u32, weekday: u32) -> bool {
        if !self.enabled || self.is_empty() {
            return false;
        }
        let day_ok = |d: u32| self.days.is_empty() || self.days.iter().any(|x| *x as u32 == d);
        if self.from < self.to {
            self.from <= min && min < self.to && day_ok(weekday)
        } else if min >= self.from {
            // 跨夜的"晚上这半边"：算今天
            day_ok(weekday)
        } else if min < self.to {
            // 跨夜的"过了半夜这半边"：这一段是**昨天**开始的
            day_ok((weekday + 6) % 7)
        } else {
            false
        }
    }

    /// 人类可读的时间段（日志 / 提示用）
    pub fn label(&self) -> String {
        let hm = |m: u32| format!("{:02}:{:02}", m / 60, m % 60);
        // 1440 表示"次日 0 点"，显示成 24:00 更像作息表里的写法
        let to = if self.to == 24 * 60 { "24:00".to_string() } else { hm(self.to) };
        format!("{} – {}", hm(self.from), to)
    }

    /* ── 生效周期：三种模式，但**只有一个真相** `days` ──
     *
     * 模式是 `days` 的投影，不是独立字段。这样就不可能出"模式说每天、
     * days 里却躺着周一"这种自相矛盾的状态——那类不一致一旦出现在配置里，
     * 判定和界面就会各说各话，排查成本极高。
     *
     *   everyday  → days 为空（旧单段配置天然就是这种，零迁移）
     *   workdays  → days = [0,1,2,3,4]（周一至周五）
     *   custom    → 其它任意子集
     */
    pub fn cycle_mode(&self) -> &'static str {
        // 显式模式优先。用户在「指定」里勾出周一到周五，它就是「指定」——
        // 不能因为集合恰好等于工作日就自动跳成「仅工作日」（用户报过这个 bug）。
        match self.mode.as_str() {
            "everyday" => return "everyday",
            "workdays" => return "workdays",
            "custom" => return "custom",
            _ => {}
        }
        // 老数据没有 mode：按 days 投影，行为与升级前完全一致
        if self.days.is_empty() {
            "everyday"
        } else if self.days.len() == 5 && self.days.iter().all(|d| *d < 5) {
            "workdays"
        } else {
            "custom"
        }
    }

    /// 切模式。**只动 days，不碰 from/to/开关**，所以切来切去不会丢时段。
    ///
    /// `keep` 是"上一次的自定义集合"：从 everyday 切到 custom 时，
    /// 原样恢复它比给一个空集合好——用户往往只是临时切走看一眼再切回来。
    pub fn set_cycle_mode(&mut self, mode: &str, keep: Option<&[u8]>) {
        // 显式记下模式：之后就不再看 days 猜了
        self.mode = match mode {
            "workdays" => "workdays".into(),
            "custom" => "custom".into(),
            _ => "everyday".into(),
        };
        match mode {
            "everyday" => self.days.clear(),
            "workdays" => self.days = vec![0, 1, 2, 3, 4],
            _ => {
                // 没有历史时给"周一三五"：工作日全集会被 cycle_mode 投影回
                // workdays，等于用户点了"指定"却没变化。
                let mut d: Vec<u8> = keep
                    .filter(|v| !v.is_empty())
                    .map(|v| v.to_vec())
                    .unwrap_or_else(|| vec![0, 2, 4]);
                d.retain(|x| *x < 7);
                d.sort_unstable();
                d.dedup();
                self.days = d;
            }
        }
    }

    /// 周期的一句话描述（界面 / 日志用，不参与判定）
    pub fn cycle_text(&self) -> String {
        const WD: [&str; 7] = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
        match self.cycle_mode() {
            "everyday" => "每天".into(),
            "workdays" => "仅工作日".into(),
            _ => self
                .days
                .iter()
                .filter(|d| (**d as usize) < 7)
                .map(|d| WD[*d as usize])
                .collect::<Vec<_>>()
                .join("、"),
        }
    }
}

impl Default for SleepCfg {
    fn default() -> Self {
        SleepCfg {
            enabled: false,
            from: 23 * 60,
            to: 7 * 60,
            countdown_min: 10,
            shutdown: true,
            lock_screen: true,
            unlock_min: 30,
            unlock_price: 10,
            // 默认**空** = 走旧的单段语义。老配置读进来就是这个状态，行为不变；
            // 用户在界面上点"添加时段"之后才会有 windows。
            windows: Vec::new(),
        }
    }
}

impl SleepCfg {
    /// 睡眠时段是否为空（起止相同 = 没有设置）
    pub fn is_empty(&self) -> bool {
        self.from == self.to
    }

    /// 某个"当天分钟数"是否落在睡眠时段内（左闭右开，支持跨夜）
    ///
    /// 兼容层：只看旧的单段字段。多段判定请用 `active` / `segments`，
    /// 它们会自动处理"windows 为空时退回单段"。
    pub fn covers_minute(&self, min: u32) -> bool {
        if self.is_empty() {
            return false;
        }
        if self.from < self.to {
            min >= self.from && min < self.to
        } else {
            min >= self.from || min < self.to
        }
    }

    /// 把旧字段合成"一段"，用于 windows 为空时的兼容路径。
    fn legacy_segment(&self) -> SleepWindow {
        SleepWindow {
            id: "legacy".into(),
            from: self.from,
            to: self.to,
            days: Vec::new(),
            mode: "everyday".into(),
            enabled: true,
            lock_screen: self.lock_screen,
            shutdown: self.shutdown,
            countdown_min: self.countdown_min,
        }
    }

    /// 所有"启用且非空"的时段。windows 为空 → 只有旧字段合成的那一段。
    ///
    /// 注意：总开关 `enabled` 不在这里过滤，由调用方判断——
    /// 界面要在总开关关着时仍然把各段列出来给用户改。
    pub fn segments(&self) -> Vec<SleepWindow> {
        if self.windows.is_empty() {
            let seg = self.legacy_segment();
            return if seg.is_empty() { Vec::new() } else { vec![seg] };
        }
        self.windows
            .iter()
            .filter(|w| w.enabled && !w.is_empty())
            .cloned()
            .collect()
    }

    /// 当前时刻命中的那一段（多段重叠时取**先声明的**，先声明的优先级更高）。
    pub fn active(&self, min: u32, weekday: u32) -> Option<SleepWindow> {
        if !self.enabled {
            return None;
        }
        self.segments().into_iter().find(|w| w.covers(min, weekday))
    }
}

/// 用户自己登记的浏览器（不在内置清单里的）。
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct CustomBrowser {
    /// 稳定标识（前端生成）；空则由 sanitize 补
    pub id: String,
    /// 显示名
    pub name: String,
    /// 主程序绝对路径
    pub exe: String,
    /// 扩展管理页地址（可空）
    pub ext_page: String,
}

/// 一条语录来源。
///
/// 为什么要做成"可配置的列表"而不是写死两个 if：用户可能想接自己的接口
/// （公司内部服务、自建博客的 JSON），也可能只想看内置句子。列表 + 选中 id
/// 是最小的模型，同时解决了"默认提供多个来源"和"支持自定义"。
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct QuoteFeed {
    /// 稳定 id（内置三个是写死的字符串，自定义的由前端生成）
    pub id: String,
    /// 显示名（界面上的来源标签）
    pub name: String,
    /// 类型：local（内置句子，不联网）| json（从 url 取 JSON）| text（url 返回纯文本）
    pub kind: String,
    /// 取语录用的一行地址（local 为空）
    pub url: String,
    /// 点来源标签时跳转的网站（local 为空 = 不可点）
    pub home: String,
    /// 内置来源（不允许删除，避免用户把自己的兜底删光）
    pub builtin: bool,
}

impl Default for QuoteFeed {
    fn default() -> Self {
        QuoteFeed {
            id: String::new(),
            name: String::new(),
            kind: "json".into(),
            url: String::new(),
            home: String::new(),
            builtin: false,
        }
    }
}

/// 内置来源：一个纯本地 + 两个联网。
///
/// 「内置精选」永远在，且**永远不联网**——它就是离线时的兜底。
/// 联网源都走同一套正向过滤器，取不到 / 不过滤就退到本地池，不会白屏。
pub fn default_quote_feeds() -> Vec<QuoteFeed> {
    vec![
        QuoteFeed {
            id: "local".into(),
            name: "内置精选".into(),
            kind: "local".into(),
            url: String::new(),
            home: String::new(),
            builtin: true,
        },
        QuoteFeed {
            id: "hitokoto".into(),
            name: "一言 · 励志".into(),
            kind: "json".into(),
            url: "https://v1.hitokoto.cn/?encode=json&c=k&c=d".into(),
            home: "https://hitokoto.cn".into(),
            builtin: true,
        },
        QuoteFeed {
            id: "hitokoto-poem".into(),
            name: "一言 · 诗词".into(),
            kind: "json".into(),
            url: "https://v1.hitokoto.cn/?encode=json&c=i".into(),
            home: "https://hitokoto.cn".into(),
            builtin: true,
        },
    ]
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// 进程扫描间隔（毫秒）
    pub poll_ms: u64,
    /// 演练模式：只记录不真的关掉
    pub dry_run: bool,
    /// 拦截网站时，若浏览器未安装扩展则强制关闭浏览器
    pub guard_browser: bool,
    /// 扩展心跳容忍秒数
    pub grace_secs: u64,
    /// 浏览器插件巡检
    pub browser_guard: BrowserGuardCfg,
    /// 本地通信端口
    pub port: u16,
    /// 开机自启
    pub autostart: bool,
    /// 总是以管理员身份运行（能摘掉别人的置顶属性，遮罩才压得住浮窗）
    pub run_as_admin: bool,
    /// 关闭窗口时最小化到托盘
    pub close_to_tray: bool,
    /// 主窗口置顶：让 King Of Focus 始终浮在其它窗口上面。
    ///
    /// 之前程序只会在各种场合把它 `set_always_on_top(false)`（遮罩接管、
    /// 选中目标窗口、点托盘图标……），却从来没有把它设回 true，
    /// 结果就是"有多个窗口时它永远在最底下"，用户得先把别的窗口都挪开才看得见它。
    pub always_on_top: bool,
    /// 关闭前先尝试温和关闭
    pub soft_close: bool,
    /// 网页命中自律规则时，除了关掉那个标签页，是否连整个浏览器窗口一起关掉
    pub site_close_browser: bool,
    /// 浏览器插件：把首页推荐流藏起来（YouTube / B 站 / 知乎 / 微博 / X）。
    ///
    /// 默认关：这不是"拦截"，而是"改造页面"，默认替用户做决定不合适。
    /// 打开后只隐藏**推荐流容器**，搜索、播放页、私信这些照常。
    pub feed_hide: bool,
    /// 浏览器插件：自律生效时在页面顶部显示一条专注条（剩余时间 + 正在生效的规则）。
    ///
    /// 默认开：它不改变网页内容，只是把"现在还在自律里"这件事摆在眼前——
    /// 浏览器全屏时主界面是看不见的，这条是唯一还看得见的提醒。
    pub focus_bar: bool,
    /// 自律模式生效期间是否禁止打开任务管理器（固化锁定时始终禁止，与本开关无关）
    pub block_taskmgr: bool,
    /// 另一台设备同步过来的统计摘要（不并入本机统计，单独展示）
    #[serde(default, skip_serializing_if = "PeerStats::is_empty")]
    pub peer_stats: PeerStats,
    /// 自律时段内是否允许退出程序。
    ///
    /// 开（默认，保持历史行为）：自律时段内仍可按 Ctrl+Alt+F4 / Alt+F4 退出，
    /// 也会按「关闭窗口」的常规规则处理。
    /// 关：自律时段内**禁止一切退出方式** —— 热键、Alt+F4、关窗口、设置页的
    /// 「立即强制退出」全部拒绝，直到这个时段结束。
    ///
    /// 语义是"自律时间内能不能下班"，所以默认必须是"能"，否则老配置升级上来
    /// 会突然变成关不掉，用户只能去结束进程。
    #[serde(default = "default_true")]
    pub allow_quit_in_session: bool,
    /// 全局保护进程名（强制模式不拦截）
    pub protected: Vec<String>,
    /// 浏览器自定义安装路径：browserKey → 可执行文件绝对路径。
    ///
    /// 装到非默认位置（绿色版、被改过安装目录、便携版）时自动检测找不到主程序，
    /// 「扩展页」按钮就开不了。这里让用户手动指定，打开扩展页时优先用它。
    pub browser_exe: std::collections::HashMap<String, String>,
    /// 外观：system | dark | light
    pub theme: String,
    /// 用户自己添加的浏览器（内置清单里没有的）。
    ///
    /// 内置清单只覆盖主流 Chromium / Firefox 系；有些用户用的是小众套壳
    /// （公司内部浏览器、某些国产壳），自动检测认不出来，于是"自律时段里
    /// 打开浏览器会被关闭"这条对它们完全失效。这里让用户手动登记。
    ///
    /// `id` 由前端生成（c + 时间戳）；`exe` 是主程序绝对路径，保存时校验存在。
    /// `extPage` 可空 —— 填了就在列表里给出"扩展页"按钮。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_browsers: Vec<CustomBrowser>,
    /// 界面语言：zh-CN（默认）| en。
    /// 浏览器插件通过 /api/state 读这个值，跟着软件走同一套语言。
    pub lang: String,
    /// 专注遮罩
    pub mask: MaskCfg,
    /// 自律模式生效时间段（24 段）
    pub focus_clock: ClockCfg,
    /// 休息结束时的收尾（最小化 / 关闭休息里打开的黑名单应用）
    #[serde(default)]
    pub sweep: SweepCfg,
    /// 睡眠管理（睡眠时段内锁定 + 倒计时关机）
    pub sleep: SleepCfg,
    /// 时长统计
    pub stats: StatsCfg,
    /// 分心事件（学习当中冒出来的零散想法）
    pub distract: DistractCfg,
    /// 首用向导走没走过。
    ///
    /// `None` = 老配置里没这个键 → **视为已走过**（不能让升级把老用户弹一遍）；
    /// `Some(false)` = 新装（`Config::default` 给的）→ 启动时弹向导；
    /// `Some(true)` = 走过 / 主动跳过。
    #[serde(default)]
    pub onboarded: Option<bool>,
    /// 正在进行的"试用 25 分钟"（到点由 `onboard::tick_trial` 收尾）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trial: Option<crate::onboard::Trial>,
    /// 云同步
    pub sync: SyncCfg,
    /// 自动更新
    pub update: UpdateCfg,
    /// 桌面 HUD
    pub hud: HudCfg,
    /// 提醒
    pub notify: NotifyCfg,
    /// 备份
    pub backup: BackupCfg,
    /// 用户自己写的激励语录（Hub 顶部轮换显示）。
    ///
    /// 空数组 = 只用联网取到的那条（一言）+ 本地兜底；
    /// 非空 = 自己写的这些和联网的那条一起参与轮换，界面上标明来源。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_quotes: Vec<String>,
    /// 可选的全部语录来源（默认三个内置，可增删自定义）
    #[serde(default = "default_quote_feeds")]
    pub quote_feeds: Vec<QuoteFeed>,
    /// 当前选中的来源 id（空 = 用列表里第一个）
    #[serde(default)]
    pub quote_feed: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            poll_ms: 1000,
            dry_run: false,
            peer_stats: PeerStats::default(),
            guard_browser: true,
            grace_secs: 90,
            browser_guard: BrowserGuardCfg::default(),
            port: 27315,
            autostart: false,
            run_as_admin: false,
            close_to_tray: true,
            always_on_top: false,
            soft_close: true,
            site_close_browser: true,
            feed_hide: false,
            focus_bar: true,
            block_taskmgr: true,
            allow_quit_in_session: true,
            protected: default_protected(),
            browser_exe: std::collections::HashMap::new(),
            theme: "system".into(),
            lang: "zh-CN".into(),
            mask: MaskCfg::default(),
            focus_clock: ClockCfg::default(),
            sweep: SweepCfg::default(),
            distract: DistractCfg::default(),
            // 新装默认没走过向导；老配置读到的是 None（= 已走过）
            onboarded: Some(false),
            trial: None,
            sleep: SleepCfg::default(),
            stats: StatsCfg::default(),
            sync: SyncCfg::default(),
            update: UpdateCfg::default(),
            hud: HudCfg::default(),
            notify: NotifyCfg::default(),
            backup: BackupCfg::default(),
            custom_quotes: Vec::new(),
            custom_browsers: Vec::new(),
            quote_feeds: default_quote_feeds(),
            quote_feed: "hitokoto".into(),
        }
    }
}

pub fn default_protected() -> Vec<String> {
    [
        "explorer", "taskmgr", "csrss", "wininit", "winlogon", "services", "lsass", "smss",
        "svchost", "dwm", "fontdrvhost", "sihost", "ctfmon", "runtimebroker",
        "shellexperiencehost", "startmenuexperiencehost", "searchhost", "searchapp",
        "textinputhost", "applicationframehost", "systemsettings", "lockapp",
        "useroobebroker", "msedgewebview2", "widgets", "securityhealthsystray",
        "securityhealthservice", "wudfhost", "dllhost", "conhost", "wmiprvse",
        "zilv-dawang", "自律大王", "king-of-focus", "regedit", "mmc", "logonui", "consent",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    pub version: u32,
    /// 自律规则列表。
    ///
    /// 这个字段以前叫 `lists`（v0.1.7 之前），JSON 键是 `lists`。
    /// 改名后必须继续读得懂老配置，否则升级一次用户的自律规则就全丢了，
    /// 所以这里留了 `alias`：反序列化接受 `lists`，序列化只写 `rules`。
    #[serde(alias = "lists")]
    pub rules: Vec<Rule>,
    pub settings: Settings,
    /// 最后修改时间（云同步冲突判定用）
    pub updated_at: i64,
    /// 积分账户
    pub points: Points,
}

impl Default for Config {
    fn default() -> Self {
        let weekdays_19 = |start: u32, end: u32| vec![Slot { start, end }];
        let mut l = Rule {
            id: "seed-study".into(),
            name: "自律时间".into(),
            enabled: false,
            mode: "blacklist".into(),
            apps: vec![],
            sites: vec![],
            exceptions: vec![],
            schedule: vec![
                weekdays_19(19 * 60, 21 * 60 + 30),
                weekdays_19(19 * 60, 21 * 60 + 30),
                weekdays_19(19 * 60, 21 * 60 + 30),
                weekdays_19(19 * 60, 21 * 60 + 30),
                weekdays_19(19 * 60, 21 * 60 + 30),
                weekdays_19(9 * 60, 11 * 60 + 30),
                weekdays_19(9 * 60, 11 * 60 + 30),
            ],
            autolaunch: AutoLaunchCfg::default(),
            lock: Lock::default(),
            color: "#ff9f43".into(),
            extra_protected: vec![],
            brk: BreakCfg {
                kind: "pomodoro".into(),
                work_min: 50,
                break_min: 10,
            },
            hard: true,
        };
        l.id = "seed-study".into();
        Config {
            version: 2,
            rules: vec![l],
            settings: Settings::default(),
            updated_at: chrono::Local::now().timestamp(),
            points: Points::default(),
        }
    }
}

/// 运行期拦截记录
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub ts: i64,
    /// app | site
    pub kind: String,
    pub target: String,
    pub rule: String,
    pub detail: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 改名兼容：老配置里这个数组叫 `lists`，升级后必须照样读得出来，
    /// 否则用户升级一次就把自己所有规则丢了。
    #[test]
    fn old_lists_key_still_parses() {
        let old = r#"{"version":1,"lists":[{"id":"a","name":"旧规则","mode":"blacklist"},
            {"id":"b","name":"白名单组","mode":"whitelist"}]}"#;
        let c: Config = serde_json::from_str(old).expect("老配置必须能解析");
        assert_eq!(c.rules.len(), 2);
        assert_eq!(c.rules[0].name, "旧规则");
        assert_eq!(c.rules[1].mode, "whitelist");

        // 写回去只用新名字
        let out = serde_json::to_string(&c).unwrap();
        assert!(out.contains("\"rules\""), "{out}");
        assert!(!out.contains("\"lists\""), "{out}");
    }

    /// 界面语言只有两档：异常值（含老配置没有这个键）一律回落简体中文。
    #[test]
    fn lang_falls_back_to_zh() {
        let mut c = Config::default();
        assert_eq!(c.settings.lang, "zh-CN", "默认必须是简体中文");
        c.settings.lang = "fr".into();
        crate::cfg::sanitize(&mut c);
        assert_eq!(c.settings.lang, "zh-CN");
        c.settings.lang = "en".into();
        crate::cfg::sanitize(&mut c);
        assert_eq!(c.settings.lang, "en", "en 要保留");
    }

    /// 自定义浏览器：空名/空路径要剔掉、按 exe 去重、id 自动补
    #[test]
    fn custom_browsers_are_sanitized() {
        let mut c = Config::default();
        c.settings.custom_browsers = vec![
            CustomBrowser { id: String::new(), name: "  公司浏览器  ".into(), exe: " C:////a////b.exe ".into(), ext_page: String::new() },
            CustomBrowser { id: String::new(), name: "空路径".into(), exe: "   ".into(), ext_page: String::new() },
            CustomBrowser { id: String::new(), name: "重复".into(), exe: "c:////A////B.EXE".into(), ext_page: String::new() },
        ];
        crate::cfg::sanitize(&mut c);
        assert_eq!(c.settings.custom_browsers.len(), 1, "空的与重复的都要剔掉");
        assert_eq!(c.settings.custom_browsers[0].name, "公司浏览器");
        assert!(!c.settings.custom_browsers[0].id.is_empty(), "id 要自动补");
    }

    /// mode 三值：写错的一律回落 blacklist（最保守）
    #[test]
    fn mode_has_three_values() {
        let mut c = Config::default();
        let mut mk = |m: &str| Rule { mode: m.into(), ..Rule::default() };
        c.rules = vec![mk("blacklist"), mk("whitelist"), mk("both"), mk("whatever")];
        crate::cfg::sanitize(&mut c);
        let modes: Vec<&str> = c.rules.iter().map(|r| r.mode.as_str()).collect();
        assert_eq!(modes, vec!["blacklist", "whitelist", "both", "blacklist"]);
    }
}

// ---- 使用统计的当日数据结构（`stats` 负责读写，`shared` 负责持有） ----

/// 一段**连续使用**：当天的分钟数（0..1440，`t` 不含）。
///
/// 为什么还需要它：小时桶只回答"这一小时用了多久"，回答不了
/// "几点到几点在用"——同一小时里先后用了两个软件，桶里看不出先后。
/// 明细面板要的就是这个：`09:12–10:05`、`14:20–14:58` 这样一段一段。
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub f: u16,
    pub t: u16,
}

impl Span {
    pub(crate) fn mins(&self) -> u16 {
        self.t.saturating_sub(self.f)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Acc {
    pub label: String,
    /// app | site
    pub category: String,
    pub secs: u64,
    /// 24 个小时桶
    pub hours: Vec<u32>,
    /// 同一个域名下出现过的**页面标题**及各自秒数。
    ///
    /// 为什么要单独存：一个域名（b23.tv、github.com）下面可能是几十个不同标题的页面，
    /// 只留最后一次看到的标题会让统计页的"名字"随采样时机乱跳。
    /// 这里按标题累计，聚合时取最大的那个当主标题，同时能说出"共 N 个页面"。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub titles: BTreeMap<String, u64>,
    /// 这条站点是用哪些浏览器打开的（浏览器显示名 → 秒数）。
    ///
    /// 为什么需要：同一个域名可能今天用 Chrome 看、明天用 Edge 看，
    /// 统计页只说"bilibili.com"就丢了"我平时用哪个浏览器"这个信息。
    /// 按浏览器累计，聚合时取最大的那个当主浏览器，界面上写成「标题（Chrome）」。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub browsers: BTreeMap<String, u64>,
    /// 这一天里**连续使用**的时间段（按分钟）。未用过的 key 不会出现。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spans: Vec<Span>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct DayFile {
    pub date: String,
    pub on: BTreeMap<String, Acc>,
    pub off: BTreeMap<String, Acc>,
}

impl DayFile {
    pub fn new(date: String) -> Self {
        DayFile {
            date,
            on: BTreeMap::new(),
            off: BTreeMap::new(),
        }
    }
}
