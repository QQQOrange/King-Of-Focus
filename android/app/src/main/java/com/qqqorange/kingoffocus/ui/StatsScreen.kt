package com.qqqorange.kingoffocus.ui

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qqqorange.kingoffocus.core.CalDay
import com.qqqorange.kingoffocus.core.Report
import com.qqqorange.kingoffocus.core.Slice
import com.qqqorange.kingoffocus.core.Span
import com.qqqorange.kingoffocus.core.StatsCal
import com.qqqorange.kingoffocus.core.StatsDay
import com.qqqorange.kingoffocus.core.StatsMath
import com.qqqorange.kingoffocus.core.StatsMetrics
import com.qqqorange.kingoffocus.core.UsageAccess
import com.qqqorange.kingoffocus.core.StatsStore
import com.qqqorange.kingoffocus.core.fmtDuration
import com.qqqorange.kingoffocus.data.Config
import com.qqqorange.kingoffocus.data.ReportStore
import com.qqqorange.kingoffocus.loadLaunchableApps
import com.qqqorange.kingoffocus.toast
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.format.DateTimeFormatter
import kotlin.math.atan2
import kotlin.math.min
import kotlin.math.sqrt

/**
 * 使用统计 —— 与桌面端「统计」页同一套结构，按手机屏幕重排成纵向四段。
 *
 * ```
 * ┌ 双轨 tab：自律时段内 / 时段外 / 汇总
 * ├ 视图：[按日][按周][按月]   + 周期 ‹ ›
 * ├ 饼图（甜甜圈 + 合计 + 前几名图例）
 * ├ 日历（跟着视图变：24 小时竖轨 / 7 列周轨 / 月网格）
 * ├ 明细（每一项：色点 · 名称 · 时长 · 占比，点开看连续使用段）
 * └ 报告（可复制 / 分享）
 * ```
 *
 * 为什么三块必须联动：它们回答的是同一个问题——"这段时间我都在干什么"。
 * 饼图给比例、日历给分布、明细给清单；任何一块换个周期而别的没换，
 * 读者就会看到"上面 3 小时、下面 5 小时"。所以周期只有一个状态（[view] + [anchor]），
 * 三块都从它算出来（与桌面 `statsTabKey()` / `calRange()` 的单一来源思路一致）。
 *
 * 配色也只有一个来源：饼图前 8 名先占色，日历与明细沿用同一份
 * （[StatsCal.colorSlots]），所以同一个应用在三处永远是同一个颜色。
 */
@Composable
fun StatsScreen(cfg: Config) {
    val ctx = LocalContext.current
    var bump by remember { mutableStateOf(0) }
    val now = LocalDateTime.now()
    val today = now.toLocalDate()

    // 口径说明：统计页最容易被误读的不是数字，是"这个数字是什么意思"。
    // 误读一次，用户就会开始怀疑整套数据，然后关掉统计。
    var help by remember { mutableStateOf(false) }

    // 双轨：true = 自律生效中，false = 时段外，null = 汇总
    var tab by remember { mutableStateOf<Boolean?>(null) }
    // 视图与锚点：三块共用（唯一状态）
    var view by remember { mutableStateOf(StatsView.DAY) }
    var anchor by remember { mutableStateOf(today) }
    // 选中项：饼图/日历点选后，明细里高亮并展开
    var picked by remember { mutableStateOf<String?>(null) }

    val window: Pair<LocalDate, LocalDate> = remember(view, anchor) {
        when (view) {
            StatsView.DAY -> anchor to anchor
            StatsView.WEEK -> StatsCal.weekWindow(anchor)
            StatsView.MONTH -> StatsCal.monthWindow(anchor)
        }
    }
    val days: List<Pair<LocalDate, StatsDay>> = remember(bump, window) {
        StatsStore.range(window.first, window.second)
    }
    val calDays: List<Pair<LocalDate, CalDay>> = remember(days, tab) {
        days.map { (d, day) -> d to StatsCal.day(day, tab) }
    }
    val total = remember(days, tab) { StatsMath.total(days, tab) }
    val onSecs = remember(days) { StatsMath.total(days, true) }
    val offSecs = remember(days) { StatsMath.total(days, false) }
    // 日均按"窗口里真实有几天"算（月视图铺满整周，但不能把日均摊到 35 天上）
    val avgBase = remember(window) {
        val real = if (view == StatsView.MONTH) anchor.lengthOfMonth() else 0
        if (real > 0) real else {
            (window.second.toEpochDay() - window.first.toEpochDay() + 1).toInt().coerceAtLeast(1)
        }
    }

    // 权限状态（只读判定，不写盘）：决定顶部横幅与空态文案
    val access = remember(cfg.stats.usageGrantedOnce, cfg.stats.usageAsked, cfg.enabled) {
        UsageAccess.read(ctx, cfg)
    }

    val labels = remember { loadLaunchableApps(ctx).associate { it.pkg to it.label } }
    fun labelOf(key: String): String = when (key) {
        "__rest" -> Loc.t("其他")
        else -> labels[key] ?: key.ifBlank { Loc.t("未知应用") }
    }

    // 三项指标（时长 / 次数 / 时段）：当前档位一份，两档各一份用于对比
    val metrics = remember(days, tab) { StatsMetrics.scope(days, tab) }
    val onScope = remember(days) { StatsMetrics.scope(days, true) }
    val offScope = remember(days) { StatsMetrics.scope(days, false) }
    val hourlyBoth = remember(days) { StatsMetrics.hourlyBoth(days) }
    // 点了 24 小时分布里的某一根柱子 → 看那个小时的明细
    var hourPick by remember { mutableStateOf<Int?>(null) }

    val slices = remember(days, tab) { StatsCal.slices(days, tab, 8) { labelOf(it) } }
    val slotOf = remember(slices, calDays) {
        val calTotals = HashMap<String, Int>()
        for ((_, d) in calDays) for (it in d.items) {
            calTotals[it.key] = (calTotals[it.key] ?: 0) + it.secs
        }
        StatsCal.colorSlots(slices, calTotals, PALETTE.size)
    }
    fun colorOf(key: String): Color {
        val slot = slotOf[key] ?: (PALETTE.lastIndex)
        return PALETTE[((slot % PALETTE.size) + PALETTE.size) % PALETTE.size]
    }

    Column(
        Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 14.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        PageHeader(Loc.t("使用统计"), Loc.t("只算你在用的时间：熄屏、锁屏、停在桌面都不计"))

        // —— 另一台设备 ——
        // 云同步会带过来对方的统计摘要（每天总时长 / 自律时长）。**不并入本机统计**：
        // 手机和电脑的使用时长是两回事，加在一起只会得到一个没意义的数字。
        if (cfg.peerStats.days.isNotEmpty()) PeerCard(cfg.peerStats)

        // — 权限横幅 —
        //
        // 三种"没有"要三句话（见 UsageAccess 的注释）：从没给过 / 被回收 / 只靠无障碍。
        // 这里不弹窗、不挡内容：统计页本身还要能看历史数据，只是把"现在记不了"
        // 或者"现在记得不准"写在最上面。
        if (access.needsAttention || access.source != UsageAccess.Source.FULL) {
            val danger = !access.canRecord || access.state == UsageAccess.State.REVOKED
            Column(
                Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(12.dp))
                    .background(
                        if (danger) MaterialTheme.colorScheme.errorContainer
                        else MaterialTheme.colorScheme.surfaceVariant,
                    )
                    .padding(horizontal = 12.dp, vertical = 10.dp),
            ) {
                Text(
                    when (access.state) {
                        UsageAccess.State.REVOKED -> Loc.t("「使用情况访问」被收回了")
                        UsageAccess.State.DENIED -> Loc.t("还没有「使用情况访问」")
                        UsageAccess.State.NOT_ASKED -> Loc.t("需要「使用情况访问」才能统计")
                        UsageAccess.State.GRANTED -> Loc.t("统计精度可以更高")
                    },
                    fontSize = 12.5.sp,
                    fontWeight = FontWeight.SemiBold,
                    color = if (danger) MaterialTheme.colorScheme.onErrorContainer else MaterialTheme.colorScheme.onSurface,
                )
                Spacer(Modifier.height(3.dp))
                Text(
                    access.summary(),
                    fontSize = 11.sp,
                    lineHeight = 16.sp,
                    color = if (danger) MaterialTheme.colorScheme.onErrorContainer else MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Spacer(Modifier.height(6.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (!access.usageGranted) {
                        TextButton(
                            contentPadding = PAD0,
                            onClick = {
                                UsageAccess.markAsked(cfg.stats)
                                runCatching { ctx.startActivity(UsageAccess.settingsIntent()) }
                            },
                        ) { Text(Loc.t("去授予使用情况访问"), fontSize = 11.5.sp) }
                    }
                    if (!access.accAlive) {
                        TextButton(
                            contentPadding = PAD0,
                            onClick = {
                                runCatching { ctx.startActivity(UsageAccess.accessibilityIntent()) }
                            },
                        ) { Text(Loc.t("开启无障碍（更准）"), fontSize = 11.5.sp) }
                    }
                }
            }
        }

        // —— 双轨 ——
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            val names = listOf(Loc.t("自律时段内"), Loc.t("时段外"), Loc.t("汇总"))
            listOf<Boolean?>(true, false, null).forEachIndexed { i, t ->
                Pill(names[i], on = tab == t, modifier = Modifier.weight(1f)) {
                    tab = t
                    picked = null
                }
            }
            // 小问号：必须"在但不抢眼"，一旦做得醒目，用户会先点它而不是先看数据。
            // 点击热区按 48dp 给足，视觉圆点仍保持 26dp（外层盒子负责点按，内层只画圆）。
            Box(
                Modifier
                    .size(48.dp)
                    .clickable { help = true },
                contentAlignment = Alignment.Center,
            ) {
                Box(
                    Modifier
                        .size(26.dp)
                        .background(MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.35f), CircleShape),
                    contentAlignment = Alignment.Center,
                ) {
                    Text("?", fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        }

        if (help) {
            AlertDialog(
                onDismissRequest = { help = false },
                confirmButton = { TextButton(onClick = { help = false }) { Text(Loc.t("明白了")) } },
                title = { Text(Loc.t("这些数字是怎么来的")) },
                text = {
                    Column(
                        Modifier.verticalScroll(rememberScrollState()),
                        verticalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        HelpBlock(
                            Loc.t("为什么分成两条轨"),
                            Loc.t("只有一秒里满足下面任一条件，才记到「自律时段内」：") +
                                Loc.t("① 有自律规则正在生效；② 正在自律时段里（番茄休息也算）；③ 正处于锁机中。") +
                                Loc.t("其余全部记到「时段外」。两条轨完全隔离、绝不相加——") +
                                Loc.t("「自律 2 小时」的意思是“有 2 小时是在自律状态下的使用时间”，不是“学了 2 小时”。"),
                        )
                        HelpBlock(
                            Loc.t("这些秒数是怎么来的"),
                            Loc.t("每 15 秒采样一次前台应用，累计成秒数。它统计的是“应用在前台的时间”，") +
                                Loc.t("不是“你有多专注”。想看专注质量，去看「分心事件」和被打断次数。"),
                        )
                        HelpBlock(
                            Loc.t("离开的时间去哪了"),
                            Loc.t("熄屏、锁屏、停在桌面、停在本软件自己身上，都不计时。") +
                                Loc.t("所以“看了两小时视频”可能只记几分钟——这是这套统计最容易被误读的地方。"),
                        )
                    }
                },
            )
        }

        // —— 视图 + 周期 ——
        Row(
            Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            StatsView.entries.forEach { v ->
                Pill(v.title, on = view == v, compact = true) {
                    view = v
                    picked = null
                }
            }
            Spacer(Modifier.weight(1f))
            TextButton(
                onClick = { anchor = shift(anchor, view, -1); picked = null },
                contentPadding = PAD0,
            ) { Text("‹", fontSize = 18.sp) }
            Text(
                periodLabel(view, window, anchor),
                fontSize = 11.5.sp,
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
            )
            TextButton(
                onClick = { anchor = shift(anchor, view, 1); picked = null },
                contentPadding = PAD0,
            ) { Text("›", fontSize = 18.sp) }
            if (anchor != today) {
                TextButton(onClick = { anchor = today; picked = null }, contentPadding = PAD0) {
                    Text(Loc.t("今天"), fontSize = 11.sp, color = MaterialTheme.colorScheme.primary)
                }
            }
        }

        // —— 三项指标 ——
        //
        // 时长、次数、时段：三个数字回答三个不同的问题。只报时长会看不出
        // "一次看了两小时"和"一天翻四十次"的区别，而那两种行为对自律的意义完全相反。
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            MetricCard(
                Modifier.weight(1f),
                Loc.t("时长"),
                fmtDuration(metrics.secs),
                Loc.t("日均 ") + fmtDuration(metrics.secs / (metrics.days.coerceAtLeast(1))),
                MaterialTheme.colorScheme.primary,
            )
            MetricCard(
                Modifier.weight(1f),
                Loc.t("次数"),
                if (metrics.sessions > 0) Loc.p("${metrics.sessions}×", "${metrics.sessions} 次") else "—",
                if (metrics.sessions > 0) {
                    Loc.t("平均 ") + fmtDuration(metrics.avgSec) + Loc.t(" · 最长 ") + fmtDuration(metrics.longestSec)
                } else {
                    Loc.t("没有分段数据")
                },
                MaterialTheme.colorScheme.secondary,
            )
            MetricCard(
                Modifier.weight(1f),
                Loc.t("时段"),
                if (metrics.peakHour >= 0) Loc.p("${metrics.peakHour}:00", "${metrics.peakHour} 点") else "—",
                if (metrics.firstMin >= 0) {
                    StatsMath.hhmm(metrics.firstMin) + "–" + StatsMath.hhmm(metrics.lastMin)
                } else {
                    Loc.t("没有记录")
                },
                MaterialTheme.colorScheme.tertiary,
            )
        }

        // —— 时段对比 ——
        //
        // 双轨的意义就在这里：同一个范围里，"自律时段内"和"时段外"各占多少。
        // 单档视图下这一块仍然显示两档——那正是判断"自律有没有起作用"的依据。
        if (onScope.secs > 0 || offScope.secs > 0) {
            SectionTitle(Loc.t("自律时段内 vs 时段外"))
            Panel {
                val sum = (onScope.secs + offScope.secs).coerceAtLeast(1)
                CompareRow(
                    label = Loc.t("自律时段内"),
                    color = MaterialTheme.colorScheme.primary,
                    secs = onScope.secs,
                    sessions = onScope.sessions,
                    share = onScope.secs * 100 / sum,
                    highlight = tab == true,
                )
                Spacer(Modifier.height(8.dp))
                CompareRow(
                    label = Loc.t("时段外"),
                    color = MaterialTheme.colorScheme.outline,
                    secs = offScope.secs,
                    sessions = offScope.sessions,
                    share = offScope.secs * 100 / sum,
                    highlight = tab == false,
                )
                Spacer(Modifier.height(8.dp))
                Text(
                    Loc.t("两者合计 ") + fmtDuration(onScope.secs + offScope.secs) +
                        Loc.t("，其中自律时段内占 ") + (onScope.secs * 100 / sum) + "%",
                    fontSize = 10.5.sp,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }

        // —— 饼图 ——
        Panel {
            if (total <= 0) {
                EmptyHint(
                    if (!cfg.stats.enabled) Loc.t("统计已关闭，去「设置 → 使用统计」打开")
                    else Loc.t("这段时间还没有这一档的数据。换一个状态看看，或者正常用一会儿手机。"),
                )
            } else {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    DonutChart(
                        slices = slices,
                        total = total,
                        colorOf = { colorOf(it) },
                        picked = picked,
                        modifier = Modifier.size(148.dp),
                        onPick = { picked = if (picked == it) null else it },
                    )
                    Spacer(Modifier.width(12.dp))
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text(fmtDuration(total), fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
                        Text(
                            Loc.t("日均 ") + fmtDuration(total / avgBase),
                            fontSize = 11.sp,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        // 只有「汇总」才谈得上占比：分档看的时候这一行没有意义
                        if (tab == null && onSecs + offSecs > 0) {
                            Text(
                                Loc.t("自律时段内 ") + (onSecs * 100 / (onSecs + offSecs)) + "%",
                                fontSize = 11.sp,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        Spacer(Modifier.height(2.dp))
                        // 图例只列前 4：再多就和下面的明细重复了
                        slices.take(4).forEach { s ->
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                Dot(colorOf(s.key))
                                Text(
                                    s.label,
                                    fontSize = 11.sp,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                    modifier = Modifier.weight(1f, fill = false),
                                )
                                Text(
                                    "  " + pct(s.secs, total) + "%",
                                    fontSize = 10.5.sp,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                        }
                    }
                }
            }
        }

        // —— 日历（随视图切换） ——
        SectionTitle(
            when (view) {
                StatsView.DAY -> Loc.t("这一天")
                StatsView.WEEK -> Loc.t("这一周")
                StatsView.MONTH -> Loc.t("这个月")
            } + " · " + trackName(tab),
        )
        Panel {
            when (view) {
                StatsView.DAY -> {
                    val d = calDays.firstOrNull { it.first == anchor }?.second
                        ?: CalDay(anchor, 0, emptyList())
                    DayTimeline(
                        day = d,
                        colorOf = { colorOf(it) },
                        picked = picked,
                        onPick = { picked = if (picked == it) null else it },
                    )
                }

                StatsView.WEEK -> WeekCalendar(
                    window = window,
                    days = calDays,
                    today = today,
                    picked = picked,
                    colorOf = { colorOf(it) },
                    onOpenDay = { d ->
                        view = StatsView.DAY
                        anchor = d
                        picked = null
                    },
                )

                StatsView.MONTH -> MonthCalendar(
                    month = anchor,
                    window = window,
                    days = calDays,
                    today = today,
                    colorOf = { colorOf(it) },
                    onOpenDay = { d ->
                        view = StatsView.DAY
                        anchor = d
                        picked = null
                    },
                )
            }
        }

        // —— 24 小时分布 ——
        //
        // 桌面端统计页的第三张卡。手机上的差别：两档叠在同一根柱子里
        // （深色 = 自律时段内，浅色 = 时段外），一眼能看出"晚上这段是自由时间还是自律时间"。
        SectionTitle(Loc.t("24 小时分布 · ") + trackName(tab))
        Panel {
            if (metrics.secs <= 0) {
                EmptyHint(Loc.t("这段时间没有记录"))
            } else {
                HourBars(
                    hourly = metrics.hourly,
                    onHourly = hourlyBoth.first,
                    offHourly = hourlyBoth.second,
                    single = tab,
                    picked = hourPick,
                    onPick = { h -> hourPick = if (hourPick == h) null else h },
                )
                Spacer(Modifier.height(6.dp))
                Text(
                    if (tab == null) {
                        Loc.t("按小时累加。深色 = 自律时段内，浅色 = 时段外；点一根柱子看那个小时的明细。")
                    } else {
                        Loc.t("按小时累加。点一根柱子看那个小时的明细。")
                    },
                    fontSize = 10.sp,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    lineHeight = 15.sp,
                )
                // 点中某个小时 → 就地列出这一小时里各应用占了多少
                val hp = hourPick
                if (hp != null) {
                    Spacer(Modifier.height(8.dp))
                    val atHour = StatsMetrics.atHour(days, tab, hp)
                    Text(
                        "%02d:00–%02d:59 · %s".format(hp, hp, fmtDuration(metrics.hourly[hp])),
                        fontSize = 11.5.sp,
                        fontWeight = FontWeight.SemiBold,
                    )
                    if (atHour.isEmpty()) {
                        Text(Loc.t("这一小时没有记录"), fontSize = 10.5.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    } else {
                        atHour.take(6).forEach { it ->
                            Row(Modifier.fillMaxWidth().padding(top = 3.dp), verticalAlignment = Alignment.CenterVertically) {
                                Dot(colorOf(it.key))
                                Text(
                                    it.label,
                                    fontSize = 11.sp,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                    modifier = Modifier.weight(1f),
                                )
                                Text(fmtDuration(it.secs), fontSize = 10.5.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                        }
                        if (atHour.size > 6) {
                            Text(Loc.p("… ${atHour.size - 6} more", "…… 还有 ${atHour.size - 6} 项"), fontSize = 10.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }
                }
            }
        }

        // —— 耗时明细 ——
        //
        // 列**全部**条目（不只饼图那 8 项）：饼图超过 8 项会合成「其他」，
        // 而明细的职责恰恰是"把每一行都列清楚"。每行带三项指标里的时长与次数，
        // 点开再看这一项的连续使用段。
        SectionTitle(Loc.p("Breakdown · ${metrics.items.size} items", "耗时明细 · ${metrics.items.size} 项"))
        Panel {
            if (metrics.items.isEmpty()) {
                EmptyHint(Loc.t("这段时间没有记录"))
            } else {
                metrics.items.forEach { it ->
                    DetailRow(
                        item = it,
                        total = metrics.secs,
                        color = colorOf(it.key),
                        expanded = picked == it.key,
                        onClick = { picked = if (picked == it.key) null else it.key },
                        spans = if (picked == it.key) {
                            StatsStore.spansOf(it.key, days, tab)
                        } else {
                            emptyList()
                        },
                    )
                }
            }
        }

        // —— 汇总 ——
        SectionTitle(Loc.t("汇总"))
        Panel {
            Row(Modifier.fillMaxWidth()) {
                KV(Loc.t("时长"), fmtDuration(onScope.secs + offScope.secs))
                KV(Loc.t("次数"), if (onScope.sessions + offScope.sessions > 0) Loc.p("${onScope.sessions + offScope.sessions}×", "${onScope.sessions + offScope.sessions} 次") else "—")
                KV(Loc.t("活跃整点"), Loc.p("${metrics.activeHours}", "${metrics.activeHours} 个"))
            }
            Spacer(Modifier.height(6.dp))
            Text(
                Loc.t("日均 ") + fmtDuration((onScope.secs + offScope.secs) / avgBase) +
                    Loc.t(" · 峰值 ") + (if (metrics.peakHour >= 0) Loc.p("${metrics.peakHour}:00 (${fmtDuration(metrics.peakSecs)})", "${metrics.peakHour} 点（${fmtDuration(metrics.peakSecs)}）") else "—") +
                    Loc.t(" · 平均一次 ") + (
                        if (onScope.sessions + offScope.sessions > 0)
                            fmtDuration((onScope.secs + offScope.secs) / (onScope.sessions + offScope.sessions))
                        else "—"
                        ),
                fontSize = 10.5.sp,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }

        // —— 报告 ——
        SectionTitle(Loc.t("报告"))
        Panel {
            // 键里必须带 window：只按 days.size 记会串期（10-30 与 10-31 都是 1 天），
            // 翻页后报告还写着前一天
            // 周期跟着视图走：按日 = 日报、按周 = 周报、按月 = 月报。
            // 这样"报告"和上面的图永远说的是同一段时间，不会出现"图是本周、
            // 报告是本月"的对不上（桌面端报告也是按 period 生成同一区间）。
            val period = when (view) {
                StatsView.DAY -> Report.Period.DAILY
                StatsView.WEEK -> Report.Period.WEEKLY
                StatsView.MONTH -> Report.Period.MONTHLY
            }
            val text = remember(bump, tab, window, view, cfg.rules.size, cfg.points) {
                Report.build(now, days, tab, cfg.rules.size, cfg.points, period) { k -> labelOf(k) }
            }
            Text(text, fontSize = 11.5.sp, lineHeight = 18.sp, color = MaterialTheme.colorScheme.onSurface)
            Spacer(Modifier.height(10.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(onClick = {
                    val cm = ctx.getSystemService(ClipboardManager::class.java)
                    cm?.setPrimaryClip(ClipData.newPlainText(Loc.t("King Of Focus 使用报告"), text))
                    toast(ctx, Loc.t("报告已复制"))
                }) { Text(Loc.t("复制"), fontSize = 12.sp) }
                OutlinedButton(onClick = {
                    runCatching {
                        ctx.startActivity(
                            Intent.createChooser(
                                Intent(Intent.ACTION_SEND).apply {
                                    type = "text/plain"
                                    putExtra(Intent.EXTRA_TEXT, text)
                                },
                                Loc.t("分享报告"),
                            ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                        )
                    }
                }) { Text(Loc.t("分享"), fontSize = 12.sp) }
                OutlinedButton(onClick = { bump += 1 }) { Text(Loc.t("刷新"), fontSize = 12.sp) }
            }
            Spacer(Modifier.height(10.dp))
            // 桌面端生成过的报告能翻出来重看；手机端以前关掉页面就没了。
            // 这里补一个最小存档：保存当前这份 + 列表（打开 / 分享 / 删除）。
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(onClick = {
                    val name = ReportStore.save(now.toLocalDate().toString() + "-" + period.name.lowercase(), text)
                    if (name.isNotBlank()) {
                        bump += 1
                        toast(ctx, Loc.t("报告已保存"))
                    } else {
                        toast(ctx, Loc.t("保存失败"))
                    }
                }) { Text(Loc.t("保存报告"), fontSize = 12.sp) }
                var showArchive by remember { mutableStateOf(false) }
                OutlinedButton(onClick = { showArchive = true }) {
                    Text(Loc.p("Saved (${ReportStore.list().size})", "已保存（${ReportStore.list().size}）"), fontSize = 12.sp)
                }
                if (showArchive) {
                    ReportArchiveDialog(ctx, onClose = { showArchive = false })
                }
            }
        }
        Spacer(Modifier.height(6.dp))
    }
}

/**
 * 报告存档列表。
 *
 * 每一项：标题（报告第一行）+ 保存时间 + 三个动作。
 * 不做"预览全文"——点「分享」本来就会把全文交给目标应用，
 * 而这层弹窗的价值是"找回上个月那份"。
 */
@Composable
private fun ReportArchiveDialog(ctx: android.content.Context, onClose: () -> Unit) {
    var items by remember { mutableStateOf(ReportStore.list()) }
    // 报告存档是一列可滚动的列表 → 底部抽屉，比居中弹窗能多放几份
    AppSheet(title = Loc.t("已保存的报告"), onDismiss = onClose) { close ->
        Column(Modifier.fillMaxWidth().heightIn(max = 420.dp).verticalScroll(rememberScrollState())) {
                if (items.isEmpty()) {
                    Text(Loc.t("还没有保存过。上面点「保存报告」就会存到本机。"), fontSize = 12.5.sp)
                }
                items.forEach { it ->
                    Column(Modifier.fillMaxWidth().padding(vertical = 6.dp)) {
                        Text(it.title.ifBlank { it.name }, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
                        Text(
                            ReportStore.whenText(it.at) + " · " + it.size + Loc.t(" 字"),
                            fontSize = 10.5.sp,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            TextButton(onClick = {
                                val t = ReportStore.read(it.name)
                                if (t.isBlank()) { toast(ctx, Loc.t("读取失败")); return@TextButton }
                                val cm = ctx.getSystemService(ClipboardManager::class.java)
                                cm?.setPrimaryClip(ClipData.newPlainText(Loc.t("King Of Focus 使用报告"), t))
                                toast(ctx, Loc.t("已复制"))
                            }) { Text(Loc.t("复制"), fontSize = 11.5.sp) }
                            TextButton(onClick = {
                                val t = ReportStore.read(it.name)
                                if (t.isBlank()) { toast(ctx, Loc.t("读取失败")); return@TextButton }
                                runCatching {
                                    ctx.startActivity(
                                        Intent.createChooser(
                                            Intent(Intent.ACTION_SEND).apply {
                                                type = "text/plain"
                                                putExtra(Intent.EXTRA_TEXT, t)
                                            },
                                            Loc.t("分享报告"),
                                        ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                                    )
                                }
                            }) { Text(Loc.t("分享"), fontSize = 11.5.sp) }
                            TextButton(onClick = {
                                ReportStore.delete(it.name)
                                items = ReportStore.list()
                            }) {
                                Text(Loc.t("删除"), fontSize = 11.5.sp, color = MaterialTheme.colorScheme.error)
                            }
                        }
                    }
                }
            }
        SheetButton(Loc.t("关闭"), primary = false) { close() }
    }
}

// ------------------------------------------------------------------ 视图模型

private enum class StatsView(val title: String) {
    DAY(Loc.t("按日")),
    WEEK(Loc.t("按周")),
    MONTH(Loc.t("按月")),
}

private val PAD0 = PaddingValues(horizontal = 4.dp, vertical = 2.dp)

/** 桌面端同一套 12 色（`PALETTE`）：两端截图摆在一起时颜色也对得上 */
private val PALETTE = listOf(
    Color(0xFFFFB020), Color(0xFFFF7A45), Color(0xFFF759AB), Color(0xFFB37FEB),
    Color(0xFF5B8CFF), Color(0xFF36CFC9), Color(0xFF52C41A), Color(0xFFA0D911),
    Color(0xFFFAAD14), Color(0xFFFF5C5C), Color(0xFF40A9FF), Color(0xFF9254DE),
)

private val WEEKDAYS = listOf(Loc.t("周一"), Loc.t("周二"), Loc.t("周三"), Loc.t("周四"), Loc.t("周五"), Loc.t("周六"), Loc.t("周日"))

private fun shift(anchor: LocalDate, view: StatsView, dir: Long): LocalDate = when (view) {
    StatsView.DAY -> anchor.plusDays(dir)
    StatsView.WEEK -> anchor.plusWeeks(dir)
    StatsView.MONTH -> anchor.plusMonths(dir)
}

private fun periodLabel(view: StatsView, w: Pair<LocalDate, LocalDate>, anchor: LocalDate): String =
    when (view) {
        StatsView.DAY -> anchor.format(DateTimeFormatter.ofPattern("MM-dd")) +
            " " + WEEKDAYS[anchor.dayOfWeek.value - 1]
        StatsView.WEEK -> w.first.format(DateTimeFormatter.ofPattern("MM-dd")) + " ~ " +
            w.second.format(DateTimeFormatter.ofPattern("MM-dd"))
        StatsView.MONTH -> anchor.year.toString() + Loc.t(" 年 ") + anchor.monthValue + Loc.t(" 月")
    }

private fun trackName(tab: Boolean?): String = when (tab) {
    true -> Loc.t("自律时段内")
    false -> Loc.t("时段外")
    null -> Loc.t("汇总")
}

private fun pct(sec: Int, total: Int): Int = if (total <= 0) 0 else (sec * 100 / total)

// ------------------------------------------------------------------ 组件

@Composable
private fun Pill(
    text: String,
    on: Boolean,
    modifier: Modifier = Modifier,
    compact: Boolean = false,
    onClick: () -> Unit,
) {
    val cs = MaterialTheme.colorScheme
    Box(
        modifier
            .background(if (on) cs.primary else cs.surfaceVariant, RoundedCornerShape(999.dp))
            .clickable(onClick = onClick)
            .padding(
                horizontal = if (compact) 10.dp else 8.dp,
                vertical = if (compact) 4.dp else 7.dp,
            ),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text,
            fontSize = if (compact) 11.sp else 11.5.sp,
            color = if (on) cs.onPrimary else cs.onSurfaceVariant,
        )
    }
}

@Composable
private fun Dot(color: Color) {
    Box(
        Modifier
            .padding(end = 6.dp)
            .size(8.dp)
            .clip(CircleShape)
            .background(color),
    )
}

/**
 * 甜甜圈。
 *
 * 为什么不做成实心饼：手机上那一圈粗细正好能容下高亮（点某项时那一块加厚），
 * 中间还能放合计——桌面 620×360 的画布才撑得开引导线，手机没有那个空间。
 * 点圆环上的某一块 = 选中这一项（明细里高亮并展开），点空洞不响应。
 */
@Composable
private fun DonutChart(
    slices: List<Slice>,
    total: Int,
    colorOf: (String) -> Color,
    picked: String?,
    modifier: Modifier = Modifier,
    onPick: (String) -> Unit,
) {
    val cs = MaterialTheme.colorScheme
    Canvas(
        modifier.pointerInput(slices, picked) {
            detectTapGestures { p ->
                val r = size.width / 2f
                val dx = p.x - r
                val dy = p.y - r
                val dist = sqrt(dx * dx + dy * dy)
                if (dist < r * 0.42f || dist > r) return@detectTapGestures
                var ang = Math.toDegrees(atan2(dy.toDouble(), dx.toDouble())).toFloat() + 90f
                if (ang < 0) ang += 360f
                var acc = 0f
                for (s in slices) {
                    val sweep = 360f * s.secs / total.coerceAtLeast(1)
                    if (ang >= acc && ang < acc + sweep) {
                        onPick(s.key)
                        return@detectTapGestures
                    }
                    acc += sweep
                }
            }
        },
    ) {
        val stroke = size.minDimension * 0.20f
        val inset = stroke / 2f + 2f
        val arcSize = Size(size.width - inset * 2, size.height - inset * 2)
        var start = -90f
        for (s in slices) {
            val sweep = 360f * s.secs / total.coerceAtLeast(1)
            val on = picked == null || picked == s.key
            drawArc(
                color = if (on) colorOf(s.key) else colorOf(s.key).copy(alpha = 0.22f),
                startAngle = start,
                sweepAngle = if (slices.size > 1) (sweep - 1.2f).coerceAtLeast(0.6f) else sweep,
                useCenter = false,
                topLeft = Offset(inset, inset),
                size = arcSize,
                style = Stroke(width = if (picked == s.key) stroke else stroke * 0.86f),
            )
            start += sweep
        }
        // 中心留白：甜甜圈中间是"洞"，不画任何东西
        drawCircle(color = cs.surface, radius = size.minDimension / 2f - stroke - 3f)
    }
}

/**
 * 当日 24 小时竖轨。
 *
 * 一块 = 一段连续使用：位置是开始时刻，高度是用了多久。
 * 这比列表快得多——是清晨还是深夜、一段是长是短，一眼就出来。
 */
@Composable
private fun DayTimeline(
    day: CalDay,
    colorOf: (String) -> Color,
    picked: String?,
    onPick: (String) -> Unit,
) {
    val cs = MaterialTheme.colorScheme
    Row(Modifier.fillMaxWidth().height(320.dp)) {
        // 左侧刻度：0 / 6 / 12 / 18 / 24 点
        Column(
            Modifier.width(26.dp).fillMaxHeight(),
            verticalArrangement = Arrangement.SpaceBetween,
        ) {
            listOf(0, 6, 12, 18).forEach {
                Text("%02d".format(it), fontSize = 8.5.sp, color = cs.onSurfaceVariant)
            }
            Text("", fontSize = 8.5.sp)
        }
        Box(Modifier.weight(1f).fillMaxHeight()) {
            Canvas(
                Modifier
                    .fillMaxSize()
                    .pointerInput(day, picked) {
                        detectTapGestures { p ->
                            val minute = (p.y / size.height * 1440f).toInt()
                            val hit = day.items.firstOrNull { item ->
                                item.spans.any { minute >= it.f && minute < it.t }
                            }
                            if (hit != null) onPick(hit.key)
                        }
                    },
            ) {
                drawRoundRect(
                    color = cs.surfaceVariant,
                    cornerRadius = CornerRadius(6f, 6f),
                )
                for (h in 0..24) {
                    val y = size.height * h / 24f
                    drawLine(
                        color = cs.outlineVariant.copy(alpha = if (h % 6 == 0) 0.5f else 0.18f),
                        start = Offset(0f, y),
                        end = Offset(size.width, y),
                        strokeWidth = if (h % 6 == 0) 1f else 0.6f,
                    )
                }
                // 短段后画：长段先铺底，短段不会被盖住
                for (item in day.items.sortedByDescending { it.secs }) {
                    val on = picked == null || picked == item.key
                    val c = colorOf(item.key)
                    for (sp in item.spans) {
                        val y = size.height * sp.f / 1440f
                        val h = (size.height * (sp.t - sp.f) / 1440f).coerceAtLeast(2.2f)
                        drawRoundRect(
                            color = if (on) c else c.copy(alpha = 0.25f),
                            topLeft = Offset(1f, y),
                            size = Size(size.width - 2f, h),
                            cornerRadius = CornerRadius(3f, 3f),
                        )
                    }
                }
            }
            if (day.secs <= 0) {
                Text(
                    Loc.t("这一天没有记录"),
                    fontSize = 11.sp,
                    color = cs.onSurfaceVariant,
                    modifier = Modifier.align(Alignment.Center),
                )
            }
        }
    }
    Spacer(Modifier.height(6.dp))
    Text(
        Loc.t("共 ") + fmtDuration(day.secs) + Loc.t("，点色块看是哪一项"),
        fontSize = 10.sp,
        color = cs.onSurfaceVariant,
    )
}

/** 周视图：7 列，每列一条 24 小时竖轨（与桌面 `calWeekHtml` 同构） */
@Composable
private fun WeekCalendar(
    window: Pair<LocalDate, LocalDate>,
    days: List<Pair<LocalDate, CalDay>>,
    today: LocalDate,
    picked: String?,
    colorOf: (String) -> Color,
    onOpenDay: (LocalDate) -> Unit,
) {
    val cs = MaterialTheme.colorScheme
    val byDate = days.associate { it.first to it.second }
    val seq = (0..6).map { window.first.plusDays(it.toLong()) }
    Row(Modifier.fillMaxWidth().height(210.dp), horizontalArrangement = Arrangement.spacedBy(3.dp)) {
        seq.forEach { d ->
            val day = byDate[d] ?: CalDay(d, 0, emptyList())
            val isToday = d == today
            Column(
                Modifier
                    .weight(1f)
                    .fillMaxHeight()
                    .clickable { onOpenDay(d) },
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Text(
                    WEEKDAYS[d.dayOfWeek.value - 1].removePrefix(Loc.t("周")),
                    fontSize = 9.sp,
                    color = if (isToday) cs.primary else cs.onSurfaceVariant,
                    fontWeight = if (isToday) FontWeight.SemiBold else FontWeight.Normal,
                )
                Text("${d.dayOfMonth}", fontSize = 10.sp, color = cs.onSurface)
                Spacer(Modifier.height(3.dp))
                Box(Modifier.weight(1f).fillMaxWidth()) {
                    Canvas(Modifier.fillMaxSize()) {
                        drawRoundRect(
                            color = cs.surfaceVariant,
                            cornerRadius = CornerRadius(4f, 4f),
                        )
                        for (item in day.items.sortedByDescending { it.secs }) {
                            val on = picked == null || picked == item.key
                            val c = colorOf(item.key)
                            for (sp in item.spans) {
                                val y = size.height * sp.f / 1440f
                                val h = (size.height * (sp.t - sp.f) / 1440f).coerceAtLeast(1.6f)
                                drawRect(
                                    color = if (on) c else c.copy(alpha = 0.25f),
                                    topLeft = Offset(0f, y),
                                    size = Size(size.width, h),
                                )
                            }
                        }
                    }
                }
                Spacer(Modifier.height(3.dp))
                Text(
                    if (day.secs > 0) fmtShort(day.secs) else "",
                    fontSize = 8.sp,
                    color = cs.onSurfaceVariant,
                )
            }
        }
    }
    Spacer(Modifier.height(6.dp))
    Text(Loc.t("点某一列看那一天"), fontSize = 10.sp, color = cs.onSurfaceVariant)
}

/** 月视图：7 列网格，每格一条横的 24 小时条（与桌面 `calMonthHtml` 同构） */
@Composable
private fun MonthCalendar(
    month: LocalDate,
    window: Pair<LocalDate, LocalDate>,
    days: List<Pair<LocalDate, CalDay>>,
    today: LocalDate,
    colorOf: (String) -> Color,
    onOpenDay: (LocalDate) -> Unit,
) {
    val cs = MaterialTheme.colorScheme
    val byDate = days.associate { it.first to it.second }
    val base = month.withDayOfMonth(1)

    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(2.dp)) {
        WEEKDAYS.forEach {
            Text(
                it.removePrefix(Loc.t("周")),
                fontSize = 9.sp,
                color = cs.onSurfaceVariant,
                modifier = Modifier.weight(1f),
                textAlign = TextAlign.Center,
            )
        }
    }
    Spacer(Modifier.height(3.dp))

    val seq = ArrayList<LocalDate>()
    var d = window.first
    while (d <= window.second) {
        seq.add(d)
        d = d.plusDays(1)
    }
    seq.chunked(7).forEach { row ->
        Row(
            Modifier.fillMaxWidth().padding(vertical = 1.dp),
            horizontalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            row.forEach { date ->
                val day = byDate[date] ?: CalDay(date, 0, emptyList())
                val inMonth = date.monthValue == base.monthValue
                val isToday = date == today
                Column(
                    Modifier
                        .weight(1f)
                        .clip(RoundedCornerShape(4.dp))
                        .background(if (isToday) cs.primary.copy(alpha = 0.10f) else Color.Transparent)
                        .clickable { onOpenDay(date) }
                        .padding(vertical = 3.dp, horizontal = 2.dp),
                ) {
                    Text(
                        "${date.dayOfMonth}",
                        fontSize = 9.5.sp,
                        color = when {
                            isToday -> cs.primary
                            inMonth -> cs.onSurface
                            else -> cs.onSurfaceVariant.copy(alpha = 0.45f)
                        },
                        fontWeight = if (isToday) FontWeight.SemiBold else FontWeight.Normal,
                    )
                    Text(
                        if (day.secs > 0) fmtShort(day.secs) else " ",
                        fontSize = 7.5.sp,
                        color = cs.onSurfaceVariant.copy(alpha = if (inMonth) 1f else 0.5f),
                        maxLines = 1,
                    )
                    Spacer(Modifier.height(2.dp))
                    Canvas(Modifier.fillMaxWidth().height(3.dp)) {
                        drawRoundRect(
                            color = cs.surfaceVariant,
                            cornerRadius = CornerRadius(2f, 2f),
                        )
                        for (item in day.items.sortedByDescending { it.secs }) {
                            val c = colorOf(item.key)
                            for (sp in item.spans) {
                                val x = size.width * sp.f / 1440f
                                val w = (size.width * (sp.t - sp.f) / 1440f).coerceAtLeast(0.8f)
                                drawRect(
                                    color = if (inMonth) c else c.copy(alpha = 0.35f),
                                    topLeft = Offset(x, 0f),
                                    size = Size(min(w, size.width - x), size.height),
                                )
                            }
                        }
                    }
                }
            }
            // 最后一行不满时补占位，格子不会被拉宽
            repeat(7 - row.size) { Spacer(Modifier.weight(1f)) }
        }
    }
    Spacer(Modifier.height(6.dp))
    Text(Loc.t("点某一天看当日时间轴"), fontSize = 10.sp, color = cs.onSurfaceVariant)
}

/** 三项指标的小卡：大数字 + 一行说明 */
@Composable
private fun MetricCard(
    modifier: Modifier,
    title: String,
    value: String,
    sub: String,
    accent: Color,
) {
    val cs = MaterialTheme.colorScheme
    Column(
        modifier
            .clip(RoundedCornerShape(12.dp))
            .background(cs.surface)
            .padding(horizontal = 10.dp, vertical = 9.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.size(6.dp).clip(CircleShape).background(accent))
            Spacer(Modifier.width(5.dp))
            Text(title, fontSize = 10.5.sp, color = cs.onSurfaceVariant)
        }
        Spacer(Modifier.height(4.dp))
        Text(
            value,
            fontSize = 15.sp,
            fontWeight = FontWeight.SemiBold,
            color = cs.onSurface,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        Text(
            sub,
            fontSize = 9.5.sp,
            color = cs.onSurfaceVariant,
            maxLines = 2,
            lineHeight = 13.sp,
        )
    }
}

/** 时段对比的一行：名称 + 时长 + 次数 + 占比条 */
@Composable
private fun CompareRow(
    label: String,
    color: Color,
    secs: Int,
    sessions: Int,
    share: Int,
    highlight: Boolean,
) {
    val cs = MaterialTheme.colorScheme
    Column(Modifier.fillMaxWidth()) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Dot(color)
            Text(
                label,
                fontSize = 12.sp,
                fontWeight = if (highlight) FontWeight.SemiBold else FontWeight.Normal,
                modifier = Modifier.weight(1f),
            )
            Text(fmtDuration(secs), fontSize = 12.sp, color = cs.onSurface)
            Text(
                "  · " + (if (sessions > 0) Loc.p("$sessions×", "$sessions 次") else "—") + "  · $share%",
                fontSize = 10.sp,
                color = cs.onSurfaceVariant,
            )
        }
        Spacer(Modifier.height(4.dp))
        Box(
            Modifier
                .fillMaxWidth()
                .height(6.dp)
                .background(cs.surfaceVariant, RoundedCornerShape(3.dp)),
        ) {
            Box(
                Modifier
                    .fillMaxWidth((share / 100f).coerceIn(0.004f, 1f))
                    .fillMaxHeight()
                    .background(color, RoundedCornerShape(3.dp)),
            )
        }
    }
}

/**
 * 24 小时分布：24 根柱，两档叠在一起。
 *
 * 单档视图只显示那一档；「汇总」把两档叠起来（深色在上、浅色在下），
 * 这样一根柱子就能回答"这一小时里有多少是自律时间"。
 */
@Composable
private fun HourBars(
    hourly: IntArray,
    onHourly: IntArray,
    offHourly: IntArray,
    single: Boolean?,
    picked: Int?,
    onPick: (Int) -> Unit,
) {
    val cs = MaterialTheme.colorScheme
    val max = hourly.maxOrNull()?.coerceAtLeast(1) ?: 1
    Column(Modifier.fillMaxWidth()) {
        Row(
            Modifier.fillMaxWidth().height(96.dp),
            horizontalArrangement = Arrangement.spacedBy(2.dp),
            verticalAlignment = Alignment.Bottom,
        ) {
            for (h in 0 until 24) {
                val total = hourly.getOrElse(h) { 0 }
                val onFrac = onHourly.getOrElse(h) { 0 }.toFloat() / max
                val offFrac = offHourly.getOrElse(h) { 0 }.toFloat() / max
                val singleFrac = total.toFloat() / max
                val sel = picked == h
                Box(
                    Modifier
                        .weight(1f)
                        .fillMaxHeight()
                        .clickable { onPick(h) },
                    contentAlignment = Alignment.BottomCenter,
                ) {
                    Column(
                        Modifier.fillMaxWidth().padding(horizontal = 0.5.dp),
                        verticalArrangement = Arrangement.Bottom,
                    ) {
                        if (single == null) {
                            // 汇总：自律时段内（深）叠在时段外（浅）上面
                            val onH = (onFrac * 96f).dp
                            val offH = (offFrac * 96f).dp
                            if (onFrac > 0) {
                                Box(
                                    Modifier.fillMaxWidth().height(onH.coerceAtLeast(1.5.dp))
                                        .background(
                                            if (sel) cs.primary else cs.primary.copy(alpha = 0.9f),
                                            RoundedCornerShape(topStart = 2.dp, topEnd = 2.dp),
                                        ),
                                )
                            }
                            if (offFrac > 0) {
                                Box(
                                    Modifier.fillMaxWidth().height(offH.coerceAtLeast(1.5.dp))
                                        .background(
                                            cs.outline.copy(alpha = if (sel) 0.55f else 0.32f),
                                            if (onFrac <= 0) RoundedCornerShape(topStart = 2.dp, topEnd = 2.dp)
                                            else RoundedCornerShape(0.dp),
                                        ),
                                )
                            }
                        } else {
                            if (singleFrac > 0) {
                                Box(
                                    Modifier.fillMaxWidth()
                                        .height((singleFrac * 96f).dp.coerceAtLeast(1.5.dp))
                                        .background(
                                            if (single) cs.primary else cs.outline.copy(alpha = 0.55f),
                                            RoundedCornerShape(topStart = 2.dp, topEnd = 2.dp),
                                        ),
                                )
                            }
                        }
                    }
                    if (sel) {
                        Box(
                            Modifier.fillMaxWidth().height(2.dp).background(cs.primary),
                        )
                    }
                }
            }
        }
        Spacer(Modifier.height(3.dp))
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            listOf(0, 6, 12, 18, 23).forEach {
                Text("$it", fontSize = 8.5.sp, color = cs.onSurfaceVariant)
            }
        }
    }
}

/**
 * 明细一行：色点 · 名称 · 时长 · 占比 + 占比条；点开看连续使用段。
 *
 * 桌面端的明细是"饼图旁的点选面板"；手机上放不下，
 * 索性把三件事（比例、时长、时段）压进同一行，点开就地展开。
 */
@Composable
private fun DetailRow(
    item: StatsMetrics.Item,
    total: Int,
    color: Color,
    expanded: Boolean,
    onClick: () -> Unit,
    spans: List<Pair<LocalDate, Span>>,
) {
    val cs = MaterialTheme.colorScheme
    val share = if (total > 0) item.secs.toFloat() / total else 0f
    Column(
        Modifier
            .fillMaxWidth()
            .clickable(onClick = onClick)
            .padding(vertical = 6.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Dot(color)
            Text(
                item.label,
                fontSize = 12.5.sp,
                fontWeight = if (expanded) FontWeight.SemiBold else FontWeight.Normal,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            Text(fmtDuration(item.secs), fontSize = 12.sp, color = cs.onSurface)
            Text(
                "  " + pct(item.secs, total) + "%",
                fontSize = 10.5.sp,
                color = cs.onSurfaceVariant,
            )
        }
        // 第二行：次数 / 平均 / 首末时刻——三项指标里除时长以外的部分
        Text(
            buildString {
                if (item.sessions > 0) {
                    append(Loc.p("${item.sessions}× · avg ", "${item.sessions} 次 · 平均 "))
                    append(fmtDuration(item.avgSec))
                    append(Loc.t(" · 最长 "))
                    append(fmtDuration(item.longestSec))
                    if (item.firstMin >= 0) {
                        append(" · ")
                        append(StatsMath.hhmm(item.firstMin))
                        append("–")
                        append(StatsMath.hhmm(item.lastMin))
                    }
                } else {
                    append(Loc.t("没有分段数据（只有小时桶）"))
                }
            },
            fontSize = 10.sp,
            color = cs.onSurfaceVariant,
            modifier = Modifier.padding(top = 2.dp),
        )
        Spacer(Modifier.height(4.dp))
        Box(
            Modifier
                .fillMaxWidth()
                .height(4.dp)
                .background(cs.surfaceVariant, RoundedCornerShape(2.dp)),
        ) {
            Box(
                Modifier
                    .fillMaxWidth(share.coerceIn(0.005f, 1f))
                    .fillMaxHeight()
                    .background(color, RoundedCornerShape(2.dp)),
            )
        }
        if (expanded) {
            if (spans.isEmpty()) {
                Text(
                    Loc.t("没有分段明细（这一段数据是分轨之前记的，只有小时桶）"),
                    fontSize = 10.5.sp,
                    color = cs.onSurfaceVariant,
                    modifier = Modifier.padding(top = 6.dp),
                )
            } else {
                Text(
                    Loc.p("${spans.size} blocks, about ", "共 ${spans.size} 段，合计约 ") + fmtDuration(spans.sumOf { it.second.mins } * 60),
                    fontSize = 10.5.sp,
                    color = cs.onSurfaceVariant,
                    modifier = Modifier.padding(top = 6.dp),
                )
                spans.take(40).forEach { (d, s) ->
                    Row(Modifier.fillMaxWidth().padding(top = 2.dp)) {
                        Text(
                            d.format(DateTimeFormatter.ofPattern("MM-dd")),
                            fontSize = 10.5.sp,
                            color = cs.onSurfaceVariant,
                            modifier = Modifier.width(42.dp),
                        )
                        Text(StatsMath.fmtSpan(s), fontSize = 10.5.sp, color = cs.onSurface)
                        Spacer(Modifier.weight(1f))
                        Text(Loc.p("${s.mins} min", "${s.mins} 分"), fontSize = 10.5.sp, color = cs.onSurfaceVariant)
                    }
                }
                if (spans.size > 40) {
                    Text(
                        Loc.p("… ${spans.size - 40} more blocks not listed", "…… 其余 ${spans.size - 40} 段未列出"),
                        fontSize = 10.sp,
                        color = cs.onSurfaceVariant,
                    )
                }
            }
        }
    }
}

/** 小格子里的时长：80 秒 → `1分`，5400 秒 → `1.5时` */
private fun fmtShort(sec: Int): String {
    if (sec <= 0) return ""
    if (sec < 60) return Loc.p("${sec}s", "${sec}秒")
    val m = sec / 60
    if (m < 60) return Loc.p("${m} min", "${m}分")
    val h = m / 60f
    return if (h >= 10) Loc.p("${h.toInt()}h", "${h.toInt()}时") else String.format(Loc.t("%.1f时"), h)
}

/**
 * 统计页顶部那条「另一台设备」。
 *
 * 数据来自云同步 / 备份带过来的统计摘要（对方设备算好的小摘要，不是原始日文件）。
 * 单独一张卡而不是并进上面的数字：并进去就等于把两台设备的时长相加，
 * 那既不是"我用了多久"，也不是"某台设备用了多久"。
 */
@Composable
private fun PeerCard(peer: com.qqqorange.kingoffocus.data.PeerStats) {
    val last7 = peer.days.sortedByDescending { it.day }.take(7)
    val total = last7.sumOf { it.total }.toInt()
    val on = last7.sumOf { it.on }.toInt()
    val who = if (peer.source == "android") Loc.t("手机") else Loc.t("桌面")
    val pct = if (total > 0) on * 100 / total else 0
    Column(
        Modifier
            .fillMaxWidth()
            .background(MaterialTheme.colorScheme.surfaceVariant, RoundedCornerShape(12.dp))
            .padding(horizontal = 12.dp, vertical = 10.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(Loc.t("另一台设备"), fontSize = 12.5.sp, fontWeight = FontWeight.SemiBold)
            Spacer(Modifier.width(6.dp))
            Text(
                who + if (peer.device.isNotBlank()) "（${peer.device}）" else "",
                fontSize = 10.5.sp,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Spacer(Modifier.height(4.dp))
        Text(
            Loc.p("Last ${last7.size} days: total ", "最近 ${last7.size} 天：总 ${com.qqqorange.kingoffocus.core.fmtDuration(total)} · ") +
                Loc.p("of which in-hours ", "其中自律时段 ${com.qqqorange.kingoffocus.core.fmtDuration(on)}（$pct%）"),
            fontSize = 11.5.sp,
        )
        val whenAt = peer.at
        Text(
            (if (whenAt > 0) {
                Loc.t("数据同步于 ") + java.text.SimpleDateFormat("MM-dd HH:mm", java.util.Locale.US)
                    .format(java.util.Date(whenAt * 1000)) + "；"
            } else "") + Loc.t("不计入上面的本机统计"),
            fontSize = 10.sp,
            lineHeight = 14.sp,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }

}

/** 口径说明里的一小段：标题 + 正文 */
@Composable
private fun HelpBlock(title: String, body: String) {
    Column {
        Text(title, fontSize = 12.5.sp, fontWeight = FontWeight.SemiBold)
        Spacer(Modifier.height(3.dp))
        Text(body, fontSize = 11.5.sp, lineHeight = 19.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}
