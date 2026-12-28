package com.qqqorange.kingoffocus.ui

import android.content.Intent
import android.net.Uri
import android.provider.Settings
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Assessment
import androidx.compose.material.icons.outlined.DateRange
import androidx.compose.material.icons.outlined.Home
import androidx.compose.material.icons.outlined.List
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qqqorange.kingoffocus.core.Caps
import com.qqqorange.kingoffocus.core.GuardEngine
import com.qqqorange.kingoffocus.core.GuardLevel
import com.qqqorange.kingoffocus.core.LockEngine
import com.qqqorange.kingoffocus.core.ScheduleEngine
import com.qqqorange.kingoffocus.core.SleepEngine
import com.qqqorange.kingoffocus.core.StatsMath
import com.qqqorange.kingoffocus.core.StatsStore
import com.qqqorange.kingoffocus.data.Config
import com.qqqorange.kingoffocus.core.PermId
import com.qqqorange.kingoffocus.core.Permissions
import com.qqqorange.kingoffocus.core.ShizukuBridge
import com.qqqorange.kingoffocus.data.Slots
import com.qqqorange.kingoffocus.data.Store
import com.qqqorange.kingoffocus.notificationsAllowed
import com.qqqorange.kingoffocus.service.GuardService
import com.qqqorange.kingoffocus.service.KofAccessibility
import com.qqqorange.kingoffocus.toast
import kotlinx.coroutines.flow.MutableStateFlow
import java.time.LocalDateTime

/** 从系统设置页回来时要重新读权限：MainActivity.onResume 里 +1 即可触发重算 */
object UiTick {
    val n = MutableStateFlow(0)
    fun bump() {
        n.value += 1
    }
}

enum class Tab(val label: String) {
    Home(Loc.t("总览")),
    Schedule(Loc.t("时段")),
    Rules(Loc.t("规则")),
    Stats(Loc.t("统计")),
    Settings(Loc.t("设置")),
}

@Composable
fun AppRoot() {
    val cfg by Store.state.collectAsState()
    var tab by remember { mutableStateOf(Tab.Home) }
    // 分心事件是一整页（日历 + 清单），不占底部导航的格子：
    // 底部已经 5 个 tab，再加就把每一项挤到看不清字了。
    var showDistract by remember { mutableStateOf(false) }
    var showReview by remember { mutableStateOf(false) }

    // 新装第一次打开：向导盖住整个界面（onboarded 只有新装是 false，
    // 老配置读到 null = 已走过，所以升级用户不会突然被弹一次）
    if (cfg.onboarded == false) {
        OnboardScreen(cfg = cfg, onExit = { /* 写完配置后 cfg 变了，这里自然退出 */ })
        return
    }

    if (showDistract) {
        // 系统返回键要能退出整页，而不是直接退出应用（手机用户的默认预期）
        androidx.activity.compose.BackHandler { showDistract = false }
        Surface(color = MaterialTheme.colorScheme.background) {
            DistractScreen(cfg = cfg, onBack = { showDistract = false })
        }
        return
    }

    if (showReview) {
        androidx.activity.compose.BackHandler { showReview = false }
        Surface(color = MaterialTheme.colorScheme.background) {
            ReviewScreen(
                onBack = { showReview = false },
                onOpenDistract = {
                    showReview = false
                    showDistract = true
                },
            )
        }
        return
    }

    Scaffold(
        containerColor = MaterialTheme.colorScheme.background,
        bottomBar = {
            NavigationBar(containerColor = MaterialTheme.colorScheme.surface) {
                Tab.entries.forEach { t ->
                    NavigationBarItem(
                        selected = tab == t,
                        onClick = { tab = t },
                        icon = {
                            Icon(
                                when (t) {
                                    Tab.Home -> Icons.Outlined.Home
                                    Tab.Schedule -> Icons.Outlined.DateRange
                                    Tab.Rules -> Icons.Outlined.List
                                    Tab.Stats -> Icons.Outlined.Assessment
                                    Tab.Settings -> Icons.Outlined.Settings
                                },
                                contentDescription = t.label,
                            )
                        },
                        // 10sp 在 320dp 宽的手机上只剩 8 个像素高的字，配合图标看很吃力。
                        // 11sp 是 Material 底部导航的下限，五个两字标签仍放得下。
                        label = { Text(t.label, fontSize = 11.sp, maxLines = 1) },
                    )
                }
            }
        },
    ) { pad ->
        Box(Modifier.fillMaxSize().padding(pad)) {
            when (tab) {
                Tab.Home -> HomeScreen(cfg)
                Tab.Schedule -> ScheduleScreen(cfg)
                Tab.Rules -> RulesScreen(cfg)
                Tab.Stats -> StatsScreen(cfg)
                Tab.Settings -> SettingsScreen(
                    cfg,
                    onOpenDistract = { showDistract = true },
                    onOpenReview = { showReview = true },
                )
            }
        }
    }
}

/**
 * 「上一段做到了吗」。
 *
 * 三档：做完了 / 一半 / 没做成。选中的变实心，再点一次撤销。
 * 为什么不放"进度 + 数量"：那会变成一个任务管理器，而这里只回答一句
 * "这一段有没有真的做出东西"。
 */
@Composable
private fun GoalReviewCard(
    ended: com.qqqorange.kingoffocus.core.DistractMath.Ended,
    onPick: (String) -> Unit,
) {
    Panel {
        Text(Loc.t("上一段的目标"), fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Spacer(Modifier.height(3.dp))
        Text(
            ended.goal,
            fontSize = 15.sp,
            fontWeight = FontWeight.SemiBold,
            maxLines = 2,
            overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
        )
        Spacer(Modifier.height(8.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            listOf("done" to Loc.t("做完了"), "partial" to Loc.t("做了一半"), "missed" to Loc.t("没做成")).forEach { (v, label) ->
                val on = ended.state == v
                val tint = when (v) {
                    "done" -> Color(0xFF3FBF7F)
                    "missed" -> Color(0xFFE05A5A)
                    else -> MaterialTheme.colorScheme.primary
                }
                Box(
                    Modifier
                        .weight(1f)
                        .background(
                            if (on) tint.copy(alpha = 0.18f) else Color.Transparent,
                            RoundedCornerShape(10.dp),
                        )
                        .border(
                            1.dp,
                            if (on) tint else MaterialTheme.colorScheme.surfaceVariant,
                            RoundedCornerShape(10.dp),
                        )
                        .clickable { onPick(v) }
                        .padding(vertical = 8.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        label,
                        fontSize = 12.sp,
                        fontWeight = if (on) FontWeight.SemiBold else FontWeight.Normal,
                        color = if (on) tint else MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }
    }
}

/**
 * 守护状态带。
 *
 * 三态：
 *  · 权限齐备 + 服务在跑 → 绿色一行（"守护中"）；
 *  · 缺权限 → 琥珀色，列出缺哪几个，点一下直达系统设置；
 *  · 权限齐备但服务没在跑 → 琥珀色，点一下当场拉起来。
 *
 * 为什么不合并进下面的权限清单：清单是"逐项体检"，可以翻着看；
 * 这一条是"总开关状态"，必须一眼可见——两者目的不同。
 */
@Composable
private fun GuardStrip(missing: List<com.qqqorange.kingoffocus.core.PermItem>, running: Boolean) {
    val ctx = LocalContext.current
    val bad = missing.isNotEmpty() || !running
    val accent = if (bad) Color(0xFFF5A524) else Color(0xFF3FBF7F)
    val head = when {
        missing.isNotEmpty() -> Loc.t("现在没有在守护")
        !running -> Loc.t("守护服务没有在运行")
        else -> Loc.t("守护中")
    }
    val detail = when {
        missing.isNotEmpty() -> missing.joinToString("、") { it.spec.title } + Loc.t(" 缺失")
        !running -> Loc.t("点一下立刻把它拉起来")
        else -> Loc.t("权限齐备 · 拦截与统计都在跑")
    }
    Surface(
        color = accent.copy(alpha = 0.12f),
        shape = RoundedCornerShape(12.dp),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Row(
            Modifier
                .clickable {
                    if (missing.isNotEmpty()) {
                        missing.first().action?.let { runCatching { ctx.startActivity(it) } }
                    } else if (!running) {
                        GuardService.sync(ctx)
                        GuardService.start(ctx)
                    }
                }
                .padding(horizontal = 12.dp, vertical = 9.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(Modifier.size(8.dp).background(accent, CircleShape))
            Spacer(Modifier.width(9.dp))
            Column(Modifier.weight(1f)) {
                Text(head, fontSize = 12.5.sp, fontWeight = FontWeight.SemiBold, color = accent)
                Text(
                    detail,
                    fontSize = 11.sp,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            if (bad) Text(Loc.t("去修复"), fontSize = 11.5.sp, color = accent)
        }
    }
}

// ---------------------------------------------------------------- 总览

@Composable
private fun HomeScreen(cfg: Config) {
    val ctx = LocalContext.current
    val tick by UiTick.n.collectAsState()
    var now by remember { mutableStateOf(LocalDateTime.now()) }
    var askOverlay by remember { mutableStateOf(false) }
    // 权限清单展开哪一项。放在页面层而不是列表内部：
    // 这个页面每秒重组一次，组件内部的 remember 会被重置成"全折叠"。
    var openPerm by remember { mutableStateOf<PermId?>(null) }

    // 一秒一拍：倒计时、睡眠状态都靠它刷新
    androidx.compose.runtime.LaunchedEffect(Unit) {
        while (true) {
            kotlinx.coroutines.delay(1000)
            now = LocalDateTime.now()
        }
    }

    val st = ScheduleEngine.stateAt(cfg, now)
    val sleeping = SleepEngine.isSleeping(cfg, now)
    val locked = LockEngine.isLockActive(cfg, now)

    val usageOk = GuardEngine.hasUsageAccess(ctx)
    val accOk = KofAccessibility.alive()
    val overlayOk = Settings.canDrawOverlays(ctx)
    val notifOk = notificationsAllowed(ctx)
    val level = Caps(accOk, ShizukuBridge.ready(), usageOk, overlayOk).level()
    // 通知权限的申请入口：只有"第一次开启自律"才有内容可发，那时才该弹
    val askNotify = rememberNotificationRequester()
    // 权限清单的唯一来源（与设置页、docs 同一份）；tick 让"从系统设置回来"后自动刷新
    val permissions = remember(tick, cfg.perm.notifAsked, cfg.perm.notifBlocked) {
        Permissions.audit(ctx, cfg)
    }

    // tick 只是用来让"从设置页回来"时重算上面几个权限
    @Suppress("UNUSED_EXPRESSION")
    tick

    // 试用 25 分钟：开始/结束都要立刻反映到页面上。
    // 注意 key 里要带 now：leftSeconds(now) 依赖当前时间，不带的话每秒重组也不会重算。
    var trialRev by remember { mutableStateOf(0) }
    val trialLeft = remember(tick, trialRev, now) {
        com.qqqorange.kingoffocus.data.TrialRunner.leftSeconds(now)
    }

    // 上一段的目标判定：打完勾要立刻在页面上看到，所以自己记一个版本号
    var goalRev by remember { mutableStateOf(0) }
    val todayKey = now.toLocalDate().toString()
    val goalsToday = remember(tick, goalRev, todayKey) {
        com.qqqorange.kingoffocus.data.GoalStore.all().filter { it.day == todayKey }
    }
    val ended = remember(tick, goalRev, goalsToday, cfg.days) {
        com.qqqorange.kingoffocus.core.DistractMath.lastEndedGoal(cfg, goalsToday, now)
    }

    // 总览只要一个总数：两轨相加（细分在「统计」页里看）。
    // 按天 + 分钟粒度刷新：不带 todayKey/分钟的话，停留在这个页面时数字会一直冻住。
    val todaySecs = remember(tick, cfg.stats.enabled, todayKey, now.minute) {
        StatsMath.total(StatsStore.today(now), null)
    }

    // 这一节被打断几次：账本口径（同一目标 30 秒内只算一次），
    // 与质押结算「一次没被打断才给奖励」问的是同一个数。
    // 段按分钟缓存：一小时里可能有两段（09:00–09:20、09:40–10:00），
    // 所以不能只按小时缓存——那会让 09:45 还显示 09:10 那一段。
    // 次数按 10 秒一档刷新：账本没有内存缓存，每秒读盘会影响滚动，
    // 而这个数字快一拍慢一拍都不影响判断。
    val segNow = remember(tick, todayKey, now.hour, now.minute) {
        com.qqqorange.kingoffocus.core.DistractMath.segmentBounds(cfg, now)
    }
    val blocksNow = remember(tick, segNow?.start, now.second / 10) {
        if (segNow == null) {
            0
        } else {
            com.qqqorange.kingoffocus.data.LedgerStore.countBetween(
                segNow.start,
                now.atZone(java.time.ZoneId.systemDefault()).toEpochSecond(),
            )
        }
    }
    // 今日成果：写了几个目标、做完几个。时长是过程，这才是结果（与桌面 `goalTotal/goalDone` 同义）
    val goalTotal = goalsToday.count { it.text.isNotBlank() }
    val goalDone = goalsToday.count { it.text.isNotBlank() && it.state == "done" }

    // 今天排了多少自律——按**分钟**算，不是数整点。
    // 15 分钟刻度和"一小时多段"都必须算准：以前 `count { it.on }` 会把
    // 09:00–09:45 记成 1 小时，越精细的表错得越多。
    val todayPlan = cfg.days.getOrNull(now.dayOfWeek.value - 1).orEmpty()
    val todayPlanMin = Slots.dayMinutes(todayPlan)
    val todaySegs = todayPlan.sumOf { Slots.windowsOf(it).size }
    val todayLongest = todayPlan.flatMap { Slots.windowsOf(it) }
        .maxOfOrNull { it.to - it.from } ?: 0

    Column(
        Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 14.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        PageHeader("King Of Focus", Loc.t("自律不是折磨自己，是把注意力还给你"))

        // 守护状态带：一眼看清"现在到底有没有在守"。
        // 放在最顶上而不是塞进权限卡里，是因为 Android 上服务被 Doze/厂商清理后会
        // **静默失效**——用户以为还在被管着，其实早就不拦了。这种事必须显眼。
        GuardStrip(permissions.filter { it.needsAttention }, GuardService.isRunning())

        // —— 状态卡 ——
        Panel {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text(
                        when {
                            sleeping -> Loc.t("睡眠时段")
                            locked -> Loc.t("锁机中")
                            st == null -> Loc.t("自由时间")
                            st.inBreak -> Loc.t("休息中")
                            else -> Loc.t("专注中")
                        },
                        fontSize = 20.sp,
                        fontWeight = FontWeight.Bold,
                    )
                    Spacer(Modifier.height(3.dp))
                    Text(
                        when {
                            sleeping -> Loc.t("手机先放一边，早上见")
                            locked -> Loc.t("整台手机先别用，应用都还在")
                            st == null -> Loc.t("现在不在自律时段，规则不生效")
                            st.inBreak -> Loc.t("休息一下，喝水、走两步")
                            else -> Loc.t("规则生效中，坚持一下")
                        },
                        fontSize = 11.5.sp,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                Column(horizontalAlignment = Alignment.End) {
                    Text(
                        when {
                            sleeping -> SleepEngine.active(cfg, now)?.leftSeconds?.let { ScheduleEngine.fmtLeft(it) } ?: "--:--"
                            locked -> ScheduleEngine.fmtLeft(LockEngine.segmentLeftSeconds(cfg, now))
                            st != null -> ScheduleEngine.fmtLeft(st.leftSeconds)
                            else -> "--:--"
                        },
                        fontSize = 26.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = MaterialTheme.colorScheme.secondary,
                    )
                    Text(
                        if (sleeping) Loc.t("距离起床") else Loc.t("本段剩余"),
                        fontSize = 10.sp,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }

            Spacer(Modifier.height(12.dp))
            HLine()
            Spacer(Modifier.height(12.dp))
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                KV(Loc.t("积分"), "${cfg.points}", MaterialTheme.colorScheme.secondary)
                KV(Loc.t("今日使用"), StatsMath.fmtDuration(todaySecs))
                KV(Loc.t("今日自律"), Slots.fmtMinutes(todayPlanMin))
            }

            // —— 现在 / 接下来 ——
            // 桌面总览顶部那一行（`ui/app.js` 的 tb-left / tb-blk）在手机上落进状态卡：
            // 手机没有横向空间铺一整条，但"下一段几点开始""这一节被打断几次"
            // 正是自由时间里最想知道的两件事。
            if (st == null && !sleeping && !locked) {
                com.qqqorange.kingoffocus.core.BriefMath.nextSegment(cfg, now)?.let { nx ->
                    Spacer(Modifier.height(8.dp))
                    Text(
                        Loc.p(
                            "Next block at ${nx.at} (in ${com.qqqorange.kingoffocus.core.BriefMath.fmtLeft(nx.inSecs)})",
                            "下一段 ${nx.at} 开始（${com.qqqorange.kingoffocus.core.BriefMath.fmtLeft(nx.inSecs)}后）",
                        ),
                        fontSize = 11.5.sp,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
            if (blocksNow > 0) {
                Spacer(Modifier.height(8.dp))
                Text(
                    Loc.p("Interrupted $blocksNow×(this block)", "这一节已被打断 $blocksNow 次"),
                    fontSize = 11.5.sp,
                    color = MaterialTheme.colorScheme.error.copy(alpha = 0.9f),
                )
            }
            if (goalTotal > 0) {
                Spacer(Modifier.height(4.dp))
                Text(
                    Loc.p("Goals today: $goalDone of $goalTotal done", "今日目标 $goalTotal 个 · 做完 $goalDone 个"),
                    fontSize = 11.sp,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }

            // 试用中：说清楚这是"临时的"，否则用户会以为排班被改了
            if (trialLeft > 0) {
                Spacer(Modifier.height(10.dp))
                Text(
                    Loc.p(
                        "Trial · ${ScheduleEngine.fmtLeft(trialLeft)} left; your schedule is restored automatically",
                        "试用中 · 还剩 ${ScheduleEngine.fmtLeft(trialLeft)}，到点自动还原你原来的时段",
                    ),
                    fontSize = 11.sp,
                    color = MaterialTheme.colorScheme.secondary,
                )
            }
            // 空闲时才给这个入口：正在专注段里再插一段试用，会把"上一段做到了吗"搅乱
            if (trialLeft <= 0 && st == null && !sleeping) {
                Spacer(Modifier.height(10.dp))
                HLine()
                Spacer(Modifier.height(10.dp))
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text(Loc.t("想现在试一下？"), fontSize = 13.sp)
                        Text(
                            Loc.t("立刻跑 25 分钟：规则照常生效、锁机遮罩也会盖上来，结束后自动还原"),
                            fontSize = 11.sp,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    Button(
                        onClick = {
                            if (com.qqqorange.kingoffocus.data.TrialRunner.start(now)) {
                                trialRev++
                                GuardService.sync(ctx)
                                toast(ctx, Loc.t("已开始 25 分钟试用，到点自动还原"))
                            } else {
                                toast(ctx, Loc.t("现在正在专注段里，先跑完这一段"))
                            }
                        },
                        colors = ButtonDefaults.buttonColors(
                            containerColor = MaterialTheme.colorScheme.secondary,
                        ),
                    ) { Text(Loc.t("试 25 分钟"), fontSize = 12.sp) }
                }
            }
        }

        // —— 上一段：做到了吗 ——
        // 为什么放在首页而不是等周复盘：记忆有保质期，隔一天再问答案就不准了。
        if (ended != null) {
            GoalReviewCard(
                ended = ended,
                onPick = { st ->
                    // 再点一次同一个 = 撤销
                    val next = if (ended.state == st) "" else st
                    com.qqqorange.kingoffocus.data.GoalStore.setState(ended.seg, next)
                    goalRev++
                },
            )
        }

        ToggleRow(
            title = Loc.t("自律总开关"),
            sub = if (cfg.enabled) Loc.t("已开启：时段、规则、锁机全部生效") else Loc.t("关闭时什么都不拦，适合刚开始设置的时候"),
            checked = cfg.enabled,
            onChange = { on ->
                if (on && !usageOk && !accOk) {
                    toast(ctx, Loc.t("先授予「使用情况访问」或「无障碍」，否则不知道你在用哪个应用"))
                }
                // 开启自律后才会有"剩余多久""这段做完了"可发，此时申请通知才讲得通；
                // 启动就弹的话用户还不知道这应用做什么，大概率直接拒绝。
                if (on && !notifOk) askNotify()
                Store.update { it.copy(enabled = on) }
                // 统计是独立的：自律关掉后，只要还在记录时长，服务就该继续跑，
                // 否则「时段外」那一轨永远是空的
                GuardService.sync(ctx)
            },
        )

        // —— 今天的时段概览 ——
        SectionTitle(Loc.t("今天"))
        Panel {
            val day = cfg.days.getOrNull(now.dayOfWeek.value - 1)
            Row(
                Modifier.fillMaxWidth().height(26.dp),
                horizontalArrangement = Arrangement.spacedBy(1.5.dp),
            ) {
                (0 until 24).forEach { h ->
                    // 一格 = 一小时。10 / 15 分钟刻度下，这一小时可能只选了 15 分钟，
                    // 那就画浅一点——和网格里的"半格"是同一句话，不然两处看着不一样。
                    val mins = day?.getOrNull(h)?.let { Slots.hourMinutes(it) } ?: 0
                    val color = when {
                        mins <= 0 -> MaterialTheme.colorScheme.surfaceVariant
                        mins >= 60 -> MaterialTheme.colorScheme.primary
                        // 比例映射到 30%–85%：只选 10 分钟也看得见，但一眼能分出"不满"
                        else -> MaterialTheme.colorScheme.primary.copy(
                            alpha = 0.3f + 0.55f * (mins / 60f),
                        )
                    }
                    Box(
                        Modifier
                            .weight(1f)
                            .fillMaxSize()
                            .background(color, androidx.compose.foundation.shape.RoundedCornerShape(3.dp)),
                    )
                }
            }
            Spacer(Modifier.height(6.dp))
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                Text("0", fontSize = 9.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                Text("12", fontSize = 9.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                Text("24", fontSize = 9.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }

            // 色条是「几点到几点」，这一行是「一共多久」：同一份排班的两个视角，
            // 所以放在同一个面板里、用和状态卡一样的 KV 层级，而不是另起一张卡。
            Spacer(Modifier.height(10.dp))
            HLine()
            Spacer(Modifier.height(10.dp))
            // 主指标占一整行：它是这一块的主角，和下面两个次要指标抢宽会挤到换行，
            // 三列等宽在 320dp 的小屏上会把"1 小时 30 分"折成两行，看着像两张卡。
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Text(Loc.t("今日自律总时长"), fontSize = 11.5.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                Spacer(Modifier.weight(1f))
                Text(
                    Slots.fmtMinutes(todayPlanMin),
                    fontSize = 17.sp,
                    fontWeight = FontWeight.SemiBold,
                    color = MaterialTheme.colorScheme.primary,
                )
            }
            Spacer(Modifier.height(3.dp))
            Text(
                if (todayPlanMin > 0) {
                    Loc.p("$todaySegs blocks", "共 $todaySegs 段") +
                        (if (todayLongest > 0) Loc.t(" · 最长一段 ") + Slots.fmtMinutes(todayLongest) else "")
                } else {
                    Loc.t("今天还没有排班")
                },
                fontSize = 10.5.sp,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            if (todayPlanMin == 0) {
                Spacer(Modifier.height(4.dp))
                Text(
                    Loc.t("今天还没排自律时段。去「时段」点一格就选中；按住空白处拖动可以一次刷好几格。"),
                    fontSize = 10.sp,
                    lineHeight = 14.sp,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }

        // —— 权限 ——
        SectionTitle(Loc.t("限制能力"))
        Panel {
            Text(
                when (level) {
                    GuardLevel.FULL -> Loc.t("完整 · 看得见、盖得住、也关不掉")
                    GuardLevel.STRONG -> Loc.t("增强 · 看得见盖得住，但设置里还能强制停止")
                    GuardLevel.BASIC -> Loc.t("基础 · 每秒轮询 + 悬浮窗遮罩")
                    GuardLevel.NONE -> Loc.t("未生效 · 还差下面几项")
                },
                fontSize = 11.5.sp,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Spacer(Modifier.height(6.dp))
            PermList(
                items = permissions,
                open = openPerm,
                onToggle = { openPerm = if (openPerm == it) null else it },
                onFix = { item ->
                    when (item.spec.id) {
                        // 悬浮窗要先讲清"为什么"再跳，所以走确认弹窗
                        PermId.OVERLAY -> askOverlay = true
                        // 通知走运行时申请（能弹窗就弹，已永久拒绝直接跳设置）
                        PermId.NOTIFICATION -> askNotify()
                        PermId.SHIZUKU -> {
                            ShizukuBridge.request(ctx)
                            toast(ctx, Loc.t("已请求 Shizuku 授权，允许后回到本页会自动连上"))
                        }
                        else -> runCatching {
                            item.action?.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)?.let { ctx.startActivity(it) }
                        }
                    }
                },
            )

            // 通知被关要单独说一句：守护还在跑，但四类通知都不会出现。
            // 不说的话，用户只会觉得"这软件怎么什么都不提醒"。
            if (!notifOk) {
                Spacer(Modifier.height(6.dp))
                Text(
                    Loc.t("通知被关：常驻状态、阶段提醒、完成通知、每日汇总都不会出现。")
                        + Loc.t("统计与拦截仍照常工作。"),
                    fontSize = 10.5.sp,
                    lineHeight = 15.sp,
                    color = MaterialTheme.colorScheme.error,
                )
            }
        }
    }

    // 悬浮窗权限：先把"为什么"讲清楚，再带用户去系统页
    if (askOverlay) {
        AlertDialog(
            onDismissRequest = { askOverlay = false },
            title = { Text(Loc.t("需要「在其他应用上层显示」")) },
            text = {
                Text(
                    Loc.t("锁机生效时，本应用要在回到桌面后立刻盖上一层遮罩；没有这个权限，")
                        + Loc.t("系统会拦住后台拉起页面，锁机会静默失效。\n\n")
                        + Loc.t("开启后回到本页，状态会自动变成「已授予」。"),
                    fontSize = 13.sp,
                )
            },
            confirmButton = {
                TextButton(onClick = {
                    askOverlay = false
                    runCatching {
                        ctx.startActivity(
                            Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, Uri.parse("package:${ctx.packageName}"))
                                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                        )
                    }
                }) { Text(Loc.t("去开启")) }
            },
            dismissButton = { TextButton(onClick = { askOverlay = false }) { Text(Loc.t("暂不")) } },
        )
    }
}

