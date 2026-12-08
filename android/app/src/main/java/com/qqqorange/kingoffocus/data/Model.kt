package com.qqqorange.kingoffocus.data

import kotlinx.serialization.Serializable
import com.qqqorange.kingoffocus.ui.Loc

/**
 * 一小时里的一个窗口：`[from, to)` 分钟。
 *
 * 手机端以前的网格是整小时一格，所以只需要一对 `from`/`to`；现在刻度可以细到
 * 10 / 15 分钟，同一小时里完全可能有"0–15 和 30–45"这种两段，那时 `wins` 非空、
 * 以它为准（见 [Slots]）。
 */
@Serializable
data class HourWin(
    val from: Int = 0,
    val to: Int = 60,
    /**
     * 段标识：同一次拖出来的连续窗口共用一个 id。
     *
     * 有了它，"相邻"不再等于"同一段"——09:00–10:00 与 10:00–11:00 是两个独立安排，
     * 锁机里"停止本段"只该停掉一个。空 id 是老数据，退回"按连续性合并"。
     */
    val seg: String = "",
)

/**
 * 一小时里的一段计划。
 *
 * 语义与 Windows 版保持一致：
 *  · `on` 决定这一小时是否被选中；
 *  · `from`/`to` 只收窄"这一小时的哪几分钟可见"，**不改变相位**；
 *  · `work`/`brk` 是番茄参数，相位锚点是整点（09:00 起算），不是窗口起点。
 *  · `wins` 非空时是窗口的**权威数据**（一小时可以有好几段）；为空时退回 `from`/`to`。
 */
@Serializable
data class HourPlan(
    val on: Boolean = false,
    val work: Int = 50,
    val brk: Int = 10,
    val from: Int = 0,
    val to: Int = 60,
    val wins: List<HourWin> = emptyList(),
    /** 单窗口时的段标识（`wins` 非空时以 `wins` 里的为准） */
    val seg: String = "",
)

/**
 * 一条自律规则 = 一份应用名单 + 模式 + 是否固化。
 *
 * Android 上没有"规则自己的时间表"这一层：什么时候生效完全由「自律时段」决定，
 * 规则只管名单。这与 Windows 版重构后的模型一致。
 */
@Serializable
data class Rule(
    val id: String = "",
    val name: String = "",
    val enabled: Boolean = true,
    /**
     * blacklist = 名单内禁止；whitelist = 只允许名单内；both = 两者同时生效。
     *
     * `both` 的语义：`packages` 是**允许名单**，`deny` 是**禁止名单**。
     * 判定顺序固定为：禁止名单 > 允许名单 > 默认（有允许名单就"名单外全禁"，没有就放行）。
     * 也就是**同一条规则里，禁止优先于允许**——把某个应用明确写进禁止名单，
     * 是比"它在允许名单里"更强的表态。
     */
    val mode: String = "blacklist",
    val packages: List<String> = emptyList(),
    /**
     * `both` 模式下的**禁止名单**（其他模式忽略）。
     *
     * 为什么不把两个名单塞进一个数组：白名单和黑名单的语义相反，
     * 混在一起就没法表达"这个允许、那个禁止"。
     */
    val deny: List<String> = emptyList(),
    /** 固化：生效期间不允许关闭自律、不允许改设置 */
    val hard: Boolean = true,
    /**
     * 桌面端给这条规则配的颜色（`#rrggbb`）。手机端只显示、不编辑。
     *
     * 以前这个字段只藏在 `carry` 里：往返不丢，但手机上永远看不到，
     * 同一条规则在两端的列表里长得不一样。现在存成真字段，列表左侧画一个色点。
     */
    val color: String = "",
    /**
     * 从桌面端备份带过来的、手机端表达不了的条目（exe 路径 / 文件夹 / 进程名 / 网站）。
     *
     * 为什么要留着：手机端只能按包名拦应用，桌面端那套 `C:\Games\x.exe`、
     * `*.bilibili.com` 在这里没有任何作用，但**不能丢**——用户拿着手机备份
     * 回桌面时，这些条目必须原样回去，否则一来一回就把桌面端的名单洗没了。
     * 它们不参与手机端判定，只做保管。
     */
    val foreign: List<PtApp> = emptyList(),
    /**
     * 这条规则原始的跨设备 JSON（仅在含桌面专属内容时非空）。
     *
     * `foreign` 只保管名单，`carry` 把时段表、锁定方式、颜色、例外这些
     * 手机端根本没有字段可放的东西整条存下来，导出时再叠回手机端可改的几项。
     * 这样"桌面 → 手机 → 桌面"才是真正无损的。
     */
    val carry: String = "",
)

/** 跨设备备份里的一个名单条目（kind: exe / dir / name / title / pkg / site） */
@Serializable
data class PtApp(
    val kind: String = "",
    val value: String = "",
    val label: String = "",
)

/**
 * 权限申请历史。
 *
 * 为什么要记：`checkSelfPermission` 只能回答"现在有没有"，分不出
 * 「从没问过」和「问过被拒」。前者该主动弹一次，后者再弹也是白弹
 * （Android 13+ 第二次拒绝后系统不再显示弹窗），只能引导去设置。
 */
@Serializable
data class PermCfg(
    /** 通知权限被问过几次（0 = 从没问过） */
    val notifAsked: Int = 0,
    /** 系统已不再弹窗（永久拒绝） */
    val notifBlocked: Boolean = false,
)

/**
 * 分心事件（就地记录 + 事后处理）。
 *
 * 为什么这些参数交给用户：每个人的"欠账耐心"完全不同——有人希望两小时催一次，
 * 有人只想在时段结束时看一眼。间隔太密会变成新的打扰，太疏等于没提醒。
 */
@Serializable
data class DistractCfg(
    /** 模块总开关：关掉后遮罩上不出现「记一笔」，也不再提醒（已记的条目都在） */
    val enabled: Boolean = true,
    /** 遮罩上「记一笔」按钮的位置：tl / tr / bl / br（默认左上角） */
    val buttonCorner: String = "tl",
    /** 未完成项的重复提醒间隔（分钟）。0 = 只在时段结束时提醒一次 */
    val remindMinutes: Int = 120,
    /** 超过这么多天的未完成项不再提醒（1–90） */
    val remindMaxDays: Int = 7,
)

@Serializable
data class NotifyCfg(
    /** 通知总开关（关掉后四类都不发；应用内状态照常显示） */
    val enabled: Boolean = true,
    /** 专注结束前多少分钟提醒，0 = 不提醒 */
    val workBefore: Int = 5,
    /** 休息结束前多少分钟提醒，0 = 不提醒 */
    val breakBefore: Int = 2,
    val breakNotify: Boolean = true,
    /**
     * 任务完成通知：专注段结束 / 休息结束的那一刻发一条。
     *
     * 和"结束前提醒"是两件事：那个是"还有 5 分钟"，这个是"这一段做完了"。
     * 只留前者的话，用户放下手机就再也不知道自己完成了。
     */
    val done: Boolean = true,
    /** 当日使用时长汇总：每天固定时间发一条（只在当天有记录时发） */
    val dailySummary: Boolean = true,
    /** 汇总时间（0–23 点），默认 22 点 */
    val dailyAt: Int = 22,
    /** 常驻通知里显示"今日进度"（已自律 X / 计划 Y），关掉只留当前状态 */
    val ongoingProgress: Boolean = true,
    /**
     * 最近一次发过「当日汇总」的日期（yyyy-MM-dd）。
     *
     * 必须落盘：服务被系统重启后内存变量会清空，只靠内存会导致
     * 同一个晚上收到两三次汇总。
     */
    val lastSummaryDay: String = "",
)

@Serializable
data class OverlayCfg(
    val blockEnabled: Boolean = true,
    val message: String = Loc.t("这段时间在自律中，这个应用不在允许范围内。"),
    /** 允许在拦截页上直接结束这一段（Android 端无法真正阻止，做成显式按钮更诚实） */
    val allowStop: Boolean = false,
)

/**
 * 备份设置。
 *
 * `password` 为空 = 导出的备份是明文 JSON（界面上会警告）；
 * 非空 = PBKDF2-HMAC-SHA256 + AES-256-GCM 信封，桌面上同一套参数解得开。
 * 它和桌面端的"备份密码"是同一个东西：两端各自保存本机的口令，
 * 想互通就得填同一个。
 */
/**
 * 自动更新配置。三端各有一份，**互不共享**：桌面端的更新设置不会同步到手机，
 * 手机端也不会因为桌面端改了源就跟着换。这是刻意的——每台设备的更新通道
 * 由它自己决定，出问题时也能各自排查。
 */
@Serializable
data class UpdateCfg(
    /** 打开应用时自动检查（不会自动装，安装永远要用户点一下） */
    val autoCheck: Boolean = true,
    /** 上次检查时间（unix 秒），用来避免每次启动都打一次 GitHub */
    val lastCheck: Long = 0L,
    /** 用户选择跳过的版本 */
    val skippedVersion: String = "",
    /** 自动检查的最小间隔（小时） */
    val intervalHours: Int = 6,
    /**
     * GitHub 个人访问令牌（fine-grained / classic 都行，只需要 public repo 读权限）。
     *
     * 为什么需要：GitHub 的 REST API 匿名调用**每小时只有 60 次**，一个共享出口 IP
     * （公司/校园网/CGNAT）很容易被别人用光，这时检查更新的报错会是 403。
     * 带上令牌是每小时 5000 次，基本不可能撞上限。
     *
     * **只保存在本机**：不进备份、不进云同步（`Portable.toDoc` 不序列化 update 配置），
     * 界面上也永远不回显（输入框是暗文、只显示"已设置"）。
     */
    val token: String = "",
    /** 最近一次查到的 API 配额（只用于显示；-1 = 还没查过） */
    val quotaLeft: Int = -1,
    val quotaLimit: Int = -1,
)

@Serializable
data class BackupCfg(val password: String = "")

/**
 * 锁机。
 *
 * 和「被拦应用 → 全屏拦截页」不是一回事：
 *   · 拦截页处理的是"你打开了某个不该开的应用"；
 *   · 锁机处理的是"现在是专注段，整台手机暂时不属于你"——
 *     走的是"回桌面 + 立刻盖上全屏遮罩"，不杀进程、不关机
 *     （Android 本来也不允许一个应用结束另一个应用）。
 *
 * 两个出口都要花积分，价格写在配置里、执行前先摆出来：
 *   · 暂停：花 [pauseCost] 分，换 [pauseMinutes] 分钟自由；
 *   · 停止：花 [stopCost] 分，把**当前这一段**的锁机整个关掉（换段自动恢复）。
 */
@Serializable
data class LockCfg(
    /** 默认关：升级后不该突然把用户锁在门外 */
    val enabled: Boolean = false,
    /**
     * gentle = 温和：可以花积分暂停或提前结束这一段；
     * strict = 强制：暂停/跳过一律不生效，必须等这一段自然走完。
     */
    val mode: String = "gentle",
    val pauseMinutes: Int = 10,
    val pauseCost: Int = 10,
    val stopCost: Int = 30,
    /**
     * 锁机开始前多少分钟提醒一次（0 = 不提醒）。
     *
     * 为什么要它：锁机是"整台手机先别用"，被它打断正在做的事（导航、付款码、
     * 正在写的消息）比打断一个应用难受得多。提前几分钟说一声，用户来得及收尾。
     * 只为**下一次锁机**发一次，不重复刷。
     */
    val beforeMin: Int = 5,
    /**
     * 锁机结束时怎么提醒。
     *
     * `none` / `notify` / `dialog` / `both`。
     * 弹窗要能盖住当前应用，而 Android 10+ 后台拉起界面需要悬浮窗或 Shizuku；
     * 拿不到时会**降级成通知**并在设置页写明，不会假装弹过。
     */
    val endNotice: String = "notify",
    /** 进入锁机 / 睡眠的那一刻震动一下（短震，不打扰别人） */
    val vibrate: Boolean = true,
    /**
     * 锁机时是否**展示整机锁机页**。默认 true（= 一直以来的行为）。
     *
     *  · true  ：按现有锁机逻辑拦——专注段里整台手机锁住（回桌面 + 全屏遮罩）；
     *  · false ：**不整机锁**。桌面可以正常用，点开黑名单里的应用才会跳一页锁机页，
     *            停 5 秒后自动回桌面；不是黑名单的应用照常用。
     *
     * 关闭时**白名单不参与判定**（没有整机锁，"只允许名单内"没有意义），
     * 这条在设置页文案里说清楚，避免用户以为白名单还生效。
     */
    val showPage: Boolean = true,
    /**
     * 锁机期的限制范围。
     *
     * `all` = 整机锁（默认，也是以前的唯一行为）：除白名单应用与紧急通道，其它一概盖住；
     * `rules` = 只按自律规则：有白名单就"仅允许名单内"，没有白名单只有黑名单就"只禁黑名单"。
     * 睡眠时段永远按 `all` 处理——它就是用来管晚上的。
     */
    val scope: String = "all",
)

/**
 * 一套自律时段方案（7×24 的排班 + 默认番茄参数）。
 *
 * 桌面端早就是"多套方案"，手机端之前只有一套。现在对齐：
 * `plans` 存全部方案，`Config.days / defWork / defBrk` 是**当前生效那一套**的镜像，
 * 这样引擎、备份、统计这些地方一行都不用改。
 */
@Serializable
data class SchedulePlan(
    val id: String = "",
    // 默认方案名跟着界面语言：英文系统上新建的方案不该叫「方案」。
    // Loc 在 KofApp.onCreate 里先于 Store.init 初始化，这里取得到值。
    val name: String = Loc.p("Plan", "方案"),
    val days: List<List<HourPlan>> = defaultDays(),
    val defWork: Int = 50,
    val defBrk: Int = 10,
    /**
     * 每小时**累计休息上限**（分钟，0 = 不限）。
     *
     * 「专注 25 + 休息 5」这种节奏一小时会跑两轮，休息合计 10 分钟；把上限设成
     * 6 分钟，第二轮休息就只给 1 分钟、之后直接跳过休息继续锁机。
     * 上限小于单次休息时，每次休息都会被截到上限。
     *
     * 为什么是"每小时"而不是"每次休息"：每个整点是番茄相位的锚点（见
     * [com.qqqorange.kingoffocus.core.ScheduleEngine]），以整点为界累计才不需要
     * 任何运行时状态——同一时刻在任何设备上算出来的结果都一致。
     */
    val defCap: Int = 0,
    /**
     * 这套时段生效时，启用**哪些**自律规则（`Rule.id`）。
     *
     * 空 = 全部（老配置没有这个字段，语义必须保持原样：所有已启用规则都生效）。
     * 非空 = 只启用列出的那几条，其余即使开着也不参与拦截。
     * 桌面端 `ClockProfile.bound` 就是这个，手机端对齐。
     */
    val bound: List<String> = emptyList(),
)

/** 一段睡眠窗口。`to <= from` 表示跨夜（23:00 → 07:00） */
@Serializable
data class SleepSegment(
    /** 起点：一天里的第几分钟 0..1439 */
    val from: Int = 1380,
    /** 终点：0..1440（1440 = 当天 24:00） */
    val to: Int = 420,
)

/**
 * 睡眠时段。
 *
 * 桌面端的语义是"到点关机"；Android 杀不掉别的应用也关不了机，所以这里落地成
 * **睡眠期间整机锁住**（回桌面 + 遮罩），并且可以用积分换一小段（比如起夜看时间）。
 * 「关机」这个动作不承诺——那是骗人。
 */
@Serializable
data class SleepCfg(
    val enabled: Boolean = false,
    val segments: List<SleepSegment> = listOf(SleepSegment()),
    val lockScreen: Boolean = true,
    /** 积分解锁一次能买多少分钟 */
    val unlockMin: Int = 10,
    /** 每分钟多少分；0 = 这段睡眠不许用积分解锁 */
    val unlockPrice: Int = 1,
)

/** 统计摘要里的一个应用 */
@Serializable
data class PeerApp(val name: String = "", val secs: Long = 0L)

/** 一天的统计摘要（总时长 / 自律时长 / 前三个应用） */
@Serializable
data class PeerDay(
    val day: String = "",
    val total: Long = 0L,
    val on: Long = 0L,
    val top: List<PeerApp> = emptyList(),
)

/**
 * **另一台设备**同步过来的统计摘要。
 *
 * 为什么不带原始统计：两端的日文件结构不同（桌面是 acc/hours/spans，手机是 24 小时桶），
 * 原样互传没人读得懂；而摘要两边都能算，且天然不会重复计数。
 * 本机统计一个字节都不动，只在统计页顶部单独一行展示。
 */
@Serializable
data class PeerStats(
    val schema: Int = 1,
    /** android | desktop */
    val source: String = "",
    val device: String = "",
    /** 这份摘要生成的时间（判断新旧用） */
    val at: Long = 0L,
    val days: List<PeerDay> = emptyList(),
)

/** 最近 [n] 天的合计（秒） */
fun PeerStats.lastDays(n: Int): Pair<Long, Long> {
    val sorted = days.sortedByDescending { it.day }.take(n)
    return sorted.sumOf { it.total } to sorted.sumOf { it.on }
}

/**
 * WebDAV 云同步（与桌面端同一个目录、同一份 config 语义）。
 *
 * 冲突策略和桌面端一致：比 `updatedAt`，新的覆盖旧的。
 * 密码只存本机配置文件里，**不随配置上传**。
 */
@Serializable
data class CloudCfg(
    val enabled: Boolean = false,
    /** 空 = 用 [CloudSync.DEFAULT_URL]（与桌面端同一个目录） */
    val url: String = CloudSync.DEFAULT_URL,
    val user: String = "",
    val pass: String = "",
    /**
     * 回到应用时自动上传一份备份（覆盖固定名字 `kof-auto-android.kofbak`）。
     *
     * 默认关：自动上传会写网盘，用户没配好之前不该偷偷往外发东西。开了之后
     * 也只在「配置有改动」且距上次尝试超过 10 分钟时才动一次，不会刷屏。
     */
    val auto: Boolean = false,
    val lastSync: Long = 0L,
    val lastStatus: String = "",
)

@Serializable
data class StatsCfg(
    /** 关掉就完全不采样（不写盘、不算）*/
    val enabled: Boolean = true,
    /**
     * 亮屏但没人动手机，还算不算"在用"。
     *
     * 桌面端的同名开关默认 **false**（用 `GetLastInputInfo`，离开超过 60 秒不计）。
     * 手机上没有等价的"最后输入时间"API，而"亮屏 + 未锁屏"本身就是很强的
     * "人就在这儿"信号（人走了手机会自动锁屏），所以这里默认 **true**。
     *
     * 关掉 = 更严格：额外要求 60 秒内有过无障碍事件；没有授无障碍权限时退回亮屏判定
     * （并如实告诉用户这条设置没生效，而不是假装生效）。
     */
    val countIdle: Boolean = true,
    /** 原始数据保留天数；桌面端同名字段默认 400 */
    val retentionDays: Int = 400,
    /**
     * 是否**曾经**拿到过「使用情况访问」。
     *
     * 为什么要记这个：`hasUsageAccess()` 只能回答"现在有没有"，分不出
     * "用户从没给过"和"给过又被系统/用户回收了"。前者只需要引导一次，
     * 后者说明用户可能是被清理软件关掉的，要明确提示"统计已暂停"。
     */
    val usageGrantedOnce: Boolean = false,
    /** 已经向用户解释过并跳转过系统设置（避免每次进前台都弹一次） */
    val usageAsked: Boolean = false,
)

@Serializable
data class Config(
    val version: Int = 1,
    /** 自律总开关：关掉时时段不生效、不拦截 */
    val enabled: Boolean = false,
    /** 7 天 × 24 小时 */
    val days: List<List<HourPlan>> = defaultDays(),
    /**
     * 时段网格的刻度（分钟）：10 或 15。
     *
     * 只影响**怎么画、怎么点**，不影响判定：窗口永远按分钟存。所以从 15 改成 10
     * 不会让已排好的时段失效——旧边界会跨在新格子中间，界面上画成半格，重涂即对齐。
     */
    val granularity: Int = 15,
    val defWork: Int = 50,
    val defBrk: Int = 10,
    /** 每小时累计休息上限（分钟，0 = 不限）；与 [SchedulePlan.defCap] 同义 */
    val defCap: Int = 0,
    val rules: List<Rule> = emptyList(),
    val points: Int = 0,
    /**
     * 累计获得（只增不减）。
     *
     * 桌面端一直有这个字段，用于「攒了多少分」的展示；手机端以前没有，
     * 导出时直接拿余额顶替 —— 而余额会被解锁消费拉低，于是「手机备份一恢复，
     * 桌面的累计获得就变小」。现在两端同义，各自记账。
     */
    val totalEarned: Int = 0,
    /** 积分解锁到什么时候（unix 秒）；解锁期间所有拦截暂停 */
    val unlockUntil: Long = 0L,
    val notify: NotifyCfg = NotifyCfg(),
    /** 分心事件（学习当中冒出的零散想法） */
    val distract: DistractCfg = DistractCfg(),
    /**
     * 首用向导走没走过。
     *
     * `null` = 老配置里没这个键 → **视为已走过**（升级不能把老用户弹一遍）；
     * `false` = 新装（`Store.load` 在配置文件不存在时显式写 false）→ 启动就弹；
     * `true` = 走过 / 主动跳过。
     */
    val onboarded: Boolean? = null,
    /** 权限申请历史（区分"从没问过"与"永久拒绝"） */
    val perm: PermCfg = PermCfg(),
    val overlay: OverlayCfg = OverlayCfg(),
    val backup: BackupCfg = BackupCfg(),
    val update: UpdateCfg = UpdateCfg(),
    val lock: LockCfg = LockCfg(),
    /**
     * **已废弃，只用于迁移。**
     *
     * 以前锁机遮罩有一套自己的允许名单，和白名单规则里的名单是两份配置，
     * 于是同一个应用可能"遮罩里能点开、规则却把它赶回桌面"。
     * 现在唯一来源是白名单规则（`GuardEngine.allowedPackages`）：
     * 这里的老数据会在 [normalize] 里并进一条白名单规则，然后清空。
     */
    val lockAllow: List<String> = emptyList(),
    /** 暂停到什么时候（unix 秒）；期间不锁、不拦 */
    val lockPausedUntil: Long = 0L,
    /**
     * 已经"停止"的那一段锁机的标识（[com.qqqorange.kingoffocus.core.LockEngine.segmentKey]）。
     * 用段标识而不是时间戳：这样"停止"只作用于这一段，下一段专注自动恢复锁机。
     */
    val lockStoppedSeg: String = "",
    /** 多套时段方案 */
    val plans: List<SchedulePlan> = emptyList(),
    /** 当前生效方案的 id；空 = 用第一套 */
    val activePlan: String = "",
    val sleep: SleepCfg = SleepCfg(),
    val cloud: CloudCfg = CloudCfg(),
    val stats: StatsCfg = StatsCfg(),
    /** 睡眠时段用积分解锁到什么时候（unix 秒） */
    val sleepUnlockUntil: Long = 0L,
    /** 另一台设备同步过来的统计摘要（不并入本机统计，单独展示） */
    val peerStats: PeerStats = PeerStats(),
    /** 整份配置的最后修改时间（unix 秒）；云同步靠它判断谁新 */
    val updatedAt: Long = 0L,
)

fun defaultDays(): List<List<HourPlan>> = List(7) { List(24) { HourPlan() } }

/** 补齐 7×24 的形状：老配置、手工改坏的文件都不至于让界面崩掉 */
fun normalizeDays(raw: List<List<HourPlan>>): List<List<HourPlan>> =
    (0 until 7).map { d ->
        val row = raw.getOrNull(d).orEmpty()
        (0 until 24).map { h ->
            val p = row.getOrNull(h) ?: HourPlan()
            var work = p.work.coerceIn(0, 60)
            var brk = p.brk.coerceIn(0, 60)
            if (brk > 0) {
                work = work.coerceIn(1, 59)
                if (work + brk > 60) brk = 60 - work
            }
            // 窗口统一走 Slots.pack：老配置只有 from/to 的会补成单窗口，
            // 手改坏的（from ≥ to）会被丢掉。**不合并**——桌面端 `ccSetHourWins`
            // 也只裁剪排序，合并只发生在"一次涂抹"里（同 seg 相接），
            // 否则用户分开设的两段会被悄悄并成一段。
            //
            // `p.seg` 必须带过去：单窗口时它就是这一段的身份，丢了之后
            // "相邻两段"在下次保存时会退回按连续性合并，段标识等于白存。
            val wins = if (p.wins.isNotEmpty()) {
                p.wins
            } else if (p.on) {
                listOf(HourWin(p.from.coerceIn(0, 59), p.to.coerceIn(1, 60), p.seg))
            } else {
                emptyList()
            }
            Slots.pack(wins, work, brk)
        }
    }

/** 老"锁机允许的应用"迁移后落到的规则 id：一直沿用，重复迁移也不会越并越多 */
private const val LOCK_ALLOW_RULE_ID = "rule-lock-allow"

/**
 * 把废弃的 `lockAllow` 并进一条白名单规则。
 *
 * 为什么不直接丢掉：用户当初勾的应用是他真实的选择，丢掉等于把"锁机时能用的应用"
 * 清空——那会让他在锁机期间连设置都打不开。并进去之后，规则页上看得见、改得动，
 * 遮罩和白名单判定读的也是同一份，两处再也不会互相矛盾。
 */
private fun migrateLockAllow(rules: List<Rule>, allow: List<String>): List<Rule> {
    val want = allow.map { it.trim() }.filter { it.isNotEmpty() }.distinct()
    if (want.isEmpty()) return rules
    val i = rules.indexOfFirst { it.id == LOCK_ALLOW_RULE_ID }
    if (i < 0) {
        return rules + Rule(
            id = LOCK_ALLOW_RULE_ID,
            name = Loc.t("允许的应用"),
            enabled = true,
            mode = "whitelist",
            packages = want,
            hard = false,
        )
    }
    val old = rules[i]
    return rules.toMutableList().also {
        it[i] = old.copy(
            enabled = true,
            mode = "whitelist",
            packages = (old.packages + want).distinct(),
        )
    }
}

/**
 * 规则清洗。
 *
 * 两件事：
 *  1. **认不出的模式一律按黑名单**——宁可少开一个口子，也不要因为一个拼写错误
 *     让整条规则变成"什么都不拦"（那正是"配了规则却不生效"的经典来源）；
 *  2. 两个名单去空白、去重，避免出现 `["com.a", "com.a"]` 这种看着是 2 个的 1 个。
 */
private fun normalizeRules(rules: List<Rule>): List<Rule> = rules.map { r ->
    r.copy(
        mode = when (r.mode) {
            "whitelist", "both" -> r.mode
            else -> "blacklist"
        },
        packages = r.packages.map { it.trim() }.filter { it.isNotEmpty() }.distinct(),
        deny = r.deny.map { it.trim() }.filter { it.isNotEmpty() }.distinct(),
    )
}

fun normalize(cfg: Config): Config {
    val days = normalizeDays(cfg.days)
    // ---- 多套方案：老配置只有一套 days，迁移成 plans[0] ----
    val oldPlans = cfg.plans.map { p ->
        p.copy(
            id = p.id.ifBlank { "plan-" + p.name.hashCode().toString(16) },
            name = p.name.ifBlank { Loc.p("Plan", "方案") },
            days = normalizeDays(p.days),
            defWork = p.defWork.coerceIn(1, 59),
            // 桌面端 sanitize 的同一条约束：一轮番茄不能超过一小时
            defBrk = p.defBrk.coerceIn(0, 59).let { b ->
                if (b > 0) b.coerceAtMost(60 - p.defWork.coerceIn(1, 59)) else b
            },
            // 上限超过一小时没有意义（一小时最多 60 分钟）；0 = 不限，保持 0
            defCap = p.defCap.coerceIn(0, 60),
            bound = p.bound.map { it.trim() }.filter { it.isNotEmpty() }.distinct(),
        )
    }.ifEmpty {
        listOf(
            SchedulePlan(
                id = "plan-default",
                name = Loc.t("默认方案"),
                days = days,
                defWork = cfg.defWork.coerceIn(1, 59),
                defBrk = cfg.defBrk.coerceIn(0, 59),
            ),
        )
    }.distinctBy { it.id }

    val activeId = oldPlans.firstOrNull { it.id == cfg.activePlan }?.id ?: oldPlans.first().id
    // days 是"当前方案"的权威数据：用户刚在网格上改完，以它为准回填进 plans
    val plans = oldPlans.map { p ->
        if (p.id == activeId) {
            p.copy(
                days = days,
                defWork = cfg.defWork.coerceIn(1, 59),
                defBrk = cfg.defBrk.coerceIn(0, 59),
                defCap = cfg.defCap.coerceIn(0, 60),
            )
        } else {
            p
        }
    }

    // 顶层 defWork / defBrk 是"当前方案"的镜像，网格涂格子时直接拿它当新段的默认值，
    // 所以它也得守同一条约束：一轮番茄不能超过一小时。
    val defW = cfg.defWork.coerceIn(1, 59)
    val defB = cfg.defBrk.coerceIn(0, 59).let { b ->
        if (b > 0) b.coerceAtMost(60 - defW) else b
    }

    // 分心事件：间隔 / 上限天数 / 按钮位置都夹到合法范围。
    // 手改配置文件写成 0 会被当成"不提醒"；写成 0.001 在整型里是 0，同样不会每 3 秒催一次。
    val dc = cfg.distract.copy(
        buttonCorner = if (cfg.distract.buttonCorner in listOf("tl", "tr", "bl", "br")) {
            cfg.distract.buttonCorner
        } else {
            "tl"
        },
        remindMinutes = cfg.distract.remindMinutes.coerceIn(0, 60 * 24 * 30),
        remindMaxDays = cfg.distract.remindMaxDays.coerceIn(1, 90),
    )

    return cfg.copy(
        days = days,
        defWork = defW,
        defBrk = defB,
        defCap = cfg.defCap.coerceIn(0, 60),
        granularity = Slots.stepOf(cfg.granularity),
        distract = dc,
        // 老的两份名单并成一份；迁移完 lockAllow 就永远是空的
        rules = normalizeRules(migrateLockAllow(cfg.rules, cfg.lockAllow)),
        plans = plans,
        activePlan = activeId,
        sleep = cfg.sleep.copy(
            // 睡眠期间**必须**锁机：这段的意义就是"晚上手机不能用"。
            // 以前的开关会让它退化成"只记一条统计"，名字叫睡眠时段却什么也不管。
            // 老配置里 lockScreen=false 的，升级后按"要锁"处理；想不被锁就关掉整个睡眠时段。
            lockScreen = true,
            segments = cfg.sleep.segments.ifEmpty { listOf(SleepSegment()) }.map {
                SleepSegment(it.from.coerceIn(0, 1439), it.to.coerceIn(0, 1440))
            },
            unlockMin = cfg.sleep.unlockMin.coerceIn(1, 240),
            unlockPrice = cfg.sleep.unlockPrice.coerceIn(0, 100),
        ),
        cloud = cfg.cloud.copy(
            // 空白 = 默认地址（老配置、手动清空都落到默认，不再"看着有地址其实没有"）；
            // 自定义地址只补末尾斜杠，绝不用默认值覆盖。
            url = CloudSync.urlOf(cfg.cloud).let { u -> if (u.endsWith("/")) u else "$u/" },
            // `enabled` 不在这里改：覆盖它会表现成"开关点了自己弹回去"。
            // 缺账号这件事由设置页提示 + [CloudAuto] / 手动同步的前置判断处理。
        ),
        points = cfg.points.coerceAtLeast(0),
        // 累计获得永远不该小于余额：老配置（没有这个字段）读进来是 0，
        // 而余额可能已经有几百，不夹的话界面会显示"累计获得 0、余额 300"。
        totalEarned = cfg.totalEarned.coerceAtLeast(cfg.points).coerceAtLeast(0),
        // 通知：结束前提醒 0–120 分钟（0 = 不提醒），汇总时间落在 0–23 点
        notify = cfg.notify.copy(
            workBefore = cfg.notify.workBefore.coerceIn(0, 120),
            breakBefore = cfg.notify.breakBefore.coerceIn(0, 120),
            dailyAt = cfg.notify.dailyAt.coerceIn(0, 23),
        ),
        perm = cfg.perm.copy(notifAsked = cfg.perm.notifAsked.coerceAtLeast(0)),
        stats = cfg.stats.copy(
            retentionDays = cfg.stats.retentionDays.coerceIn(7, 3650),
        ),
        update = cfg.update.copy(
            intervalHours = cfg.update.intervalHours.coerceIn(1, 168),
            lastCheck = cfg.update.lastCheck.coerceAtLeast(0),
            // 令牌去掉首尾空白：从浏览器复制时经常带一个换行，带着它会让
            // Authorization 头非法，GitHub 直接回 401（看起来像"令牌无效"）
            token = cfg.update.token.trim(),
        ),
        lock = cfg.lock.copy(
            mode = if (cfg.lock.mode == "strict") "strict" else "gentle",
            pauseMinutes = cfg.lock.pauseMinutes.coerceIn(1, 120),
            pauseCost = cfg.lock.pauseCost.coerceIn(0, 2000),
            stopCost = cfg.lock.stopCost.coerceIn(0, 5000),
            // 提前提醒最多一小时：再长就变成"上午就提醒你晚上十点要锁机"
            beforeMin = cfg.lock.beforeMin.coerceIn(0, 60),
            endNotice = when (cfg.lock.endNotice) {
                "none", "dialog", "both" -> cfg.lock.endNotice
                else -> "notify"
            },
            scope = if (cfg.lock.scope == "rules") "rules" else "all",
        ),
        // 名单已并进白名单规则，这里不再保留副本——两处配置就是矛盾的来源
        lockAllow = emptyList(),
    )
}

/** 应用选择器里的一项：包名 + 显示名（不参与序列化） */
data class AppInfo(val pkg: String, val label: String)
