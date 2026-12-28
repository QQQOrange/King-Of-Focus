package com.qqqorange.kingoffocus.data

import android.content.Context
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.serialization.json.Json
import java.io.File

/**
 * 配置读写。
 *
 * 两个刻意的设计：
 * 1. **原子写**：先写 .tmp 再改名。直接覆盖会先把原文件截断成 0 字节，
 *    这期间进程被杀 / 断电，配置就没了 —— Windows 版踩过这个坑（守护进程
 *    读到半截 JSON 会退回默认配置，固化判定静默失效）。
 * 2. **解析失败保底**：损坏的配置改名成 config.broken-<时间戳>.json 留档，
 *    而不是静默覆盖成默认值。
 */
object Store {
    /**
     * 上次启动时配置解析失败、留档重来的那个文件名（没发生就是 null）。
     *
     * 以前这一步是**完全静默**的：配置损坏 → 改名留档 → 回默认值，
     * 用户看到的是"规则、时段、积分全没了"，却没有任何一句话告诉他
     * 发生了什么、原始文件叫什么、还能不能找回来。
     * 界面启动时读一次这个字段，弹一句提示并清空。
     */
    @Volatile
    var brokenBackup: String? = null
        private set

    /** 取走并清空：界面只提示一次，不反复骚扰 */
    fun takeBrokenBackup(): String? = brokenBackup.also { brokenBackup = null }

    private val json = Json {
        ignoreUnknownKeys = true
        encodeDefaults = true
        prettyPrint = true
    }

    private lateinit var file: File
    private val _state = MutableStateFlow(Config())

    val state: StateFlow<Config> get() = _state
    val current: Config get() = _state.value

    @Synchronized
    fun init(ctx: Context) {
        if (::file.isInitialized) return
        val dir = File(ctx.applicationContext.filesDir, "kof").apply { mkdirs() }
        file = File(dir, "config.json")
        // 试用状态要在读配置之前就位：读完之后要据此判断"是不是该还原了"
        TrialStore.init(ctx.applicationContext)
        var cfg = normalize(load())
        val trial = TrialStore.get()
        if (trial != null && trial.until <= System.currentTimeMillis() / 1000) {
            // 上次试用中途被杀：这里补还原。不做这一步，用户手排的时段就被永久换掉了。
            cfg = normalize(cfg.copy(days = trial.originalDays, enabled = trial.originalEnabled))
            TrialStore.clear()
        }
        _state.value = cfg
        // 统计目录也在这里初始化：服务、界面、报告都从 StatsStore 读同一份
        com.qqqorange.kingoffocus.core.StatsStore.init(ctx.applicationContext)
        // 分心事件是独立的事件流（不进备份），跟配置分开初始化
        DistractStore.init(ctx.applicationContext)
        GoalStore.init(ctx.applicationContext)
        LedgerStore.init(ctx.applicationContext)
        StakeStore.init(ctx.applicationContext)
        ReviewStore.init(ctx.applicationContext)
        // 报告存档：桌面端有"生成过的报告能翻出来"，手机端也要能存下来再看
        ReportStore.init(ctx.applicationContext)
        // 恢复默认 / 重置全部之前的安全网（撤销用）
        ResetStore.init(ctx.applicationContext)
        // 权限状态机要把"首次拿到"记下来（用来区分"从没给过"和"被回收"）
        com.qqqorange.kingoffocus.core.UsageAccess.bind { block -> update(block) }
    }

    private fun load(): Config {
        // 全新安装：显式标记"没走过向导"。
        // 用 null 表示"已走过"（老配置没这个键），所以这里必须写 false，
        // 否则新装用户永远看不到引导。
        if (!file.exists()) return Config(onboarded = false)
        // 读出来就归一化。
        //
        // 以前这里只 decode：老配置里 `cloud.url` 是空串，内存里就一直是空串——
        // 界面输入框看着是空的（只剩 placeholder），而同步那边又各自判"地址为空"。
        // 归一化之后，"空 = 默认地址"这条规则在**第一次读进内存时**就成立，
        // 界面上直接显示默认地址，用户一眼能看到自己在用哪个目录。
        return runCatching { normalize(json.decodeFromString<Config>(file.readText())) }
            .getOrElse {
                // 留档再重置：用户至少还能找回规则
                val bad = File(file.parentFile, "config.broken-${System.currentTimeMillis()}.json")
                runCatching { file.copyTo(bad, overwrite = true) }
                // 记下来，让界面能说一句——静默重置是最伤人的那种"正常"
                brokenBackup = bad.name
                Config()
            }
    }

    /** 最近一次落盘失败的原因（成功为 null），给日志/界面一个能说清楚的线索 */
    @Volatile
    var lastSaveError: String? = null
        private set

    @Synchronized
    fun save(cfg: Config) {
        writeState(
            normalize(cfg).copy(
                updatedAt = System.currentTimeMillis() / 1000,
            ),
        )
    }

    /**
     * 安静写回：只改记账类字段（同步结果 / 上次同步时间等），**不刷新 updatedAt**。
     *
     * 用 save()/update() 会把 updatedAt 顶到"现在"，让自动备份永远判定"本机有新改动"，
     * 每次回到应用都重复上传一份。
     */
    @Synchronized
    fun updateQuiet(block: (Config) -> Config) {
        writeState(normalize(block(_state.value)))
    }

    /**
     * 原子落盘：写 .tmp → fsync → rename。
     *
     * 任何一步失败都**不**退化成直接写目标文件：直接写会先把原文件截断成 0 字节，
     * 写到一半失败（存储满 / 断电）就把配置整个丢了。旧文件留在原地，错误记进
     * lastSaveError 并打日志，内存状态照常更新（界面不至于卡死）。
     */
    private fun writeState(next: Config) {
        val text = json.encodeToString(Config.serializer(), next)
        val tmp = File(file.parentFile, "config.json.tmp")
        try {
            // 必须 fsync 再 rename。
            //
            // `writeText` 只把数据交给内核就返回，rename 之后如果断电/硬重启，
            // 可能出现"文件名换了但内容还是零字节/半截"——配置文件是整个 App
            // 的状态，这种损坏用户完全看不懂（规则、时段、积分一起没）。
            // FileOutputStream.getFD().sync() 把数据真正刷到闪存上。
            java.io.FileOutputStream(tmp).use { out ->
                out.write(text.toByteArray(Charsets.UTF_8))
                out.flush()
                out.fd.sync()
            }
        } catch (e: Exception) {
            runCatching { tmp.delete() }
            lastSaveError = e.message ?: e.javaClass.simpleName
            android.util.Log.e("KofStore", "写入配置临时文件失败，保留旧配置", e)
            _state.value = next
            return
        }
        if (!tmp.renameTo(file)) {
            lastSaveError = "rename config.json.tmp failed"
            android.util.Log.e("KofStore", "替换配置文件失败，保留旧配置")
            _state.value = next
            return
        }
        lastSaveError = null
        _state.value = next
    }

    @Synchronized
    fun update(block: (Config) -> Config) {
        val next = normalize(block(_state.value))
        // 不要在这里再写一次 `_state.value = next`：save() 发布的是带新 updatedAt 的
        // stamped 版本，覆盖回去会让内存的 updatedAt 落后于磁盘。
        save(next)
    }

    /** 只改内存不落盘（拖动滑块这类高频操作先用它，松手再 save） */
    @Synchronized
    fun preview(block: (Config) -> Config) {
        _state.value = normalize(block(_state.value))
    }

    @Synchronized
    fun commit() {
        save(_state.value)
    }
}
