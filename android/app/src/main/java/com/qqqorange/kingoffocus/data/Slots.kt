package com.qqqorange.kingoffocus.data

import com.qqqorange.kingoffocus.ui.Loc

/**
 * 时段窗口的算术：一小时里的若干段 `[from, to)`（分钟），每段带一个**段标识 `seg`**。
 *
 * 这套语义是照着桌面端搬过来的（`ui/app.js` 的 `hourWins` / `ccSetHourWins` /
 * `ccWinsAfter` / `ccSegIdIn`，`src-tauri` 的 `HourPlan::windows`）。手机端之前只有
 * "窗口"，没有"段"，于是有两个桌面端早就修过的毛病：
 *
 *  1. **相邻的两段会被并成一段**。09:00–10:00 和 10:00–11:00 明明是两个独立安排，
 *     只要时间贴合就会被当成一个整体——锁机里"停止本段"于是会一次停掉两段。
 *  2. **一小时里只能有一段**。`on/from/to` 只能表达一个区间，
 *     09:00–09:30 与 09:30–10:00 会被撑成整小时。
 *
 * 现在一律以 `wins` 为准（每段带自己的 `seg`），`on/from/to/seg` 只是"第一段的近似"，
 * 给老配置和老备份读。判定的唯一出口是 [windowsOf]。
 *
 * ## 三条不许破的规则（与桌面端逐字一致）
 *
 *  · **只有同一个 `seg` 的相接窗口才合并**；id 不同就是两段，哪怕严丝合缝。
 *  · 两边都没有 id（老数据）才退回"按连续性合并"，否则升级后旧排班会碎成一小时一段。
 *  · 一边有一边没有，按"不同段"处理——宁可多分一段，也不要把用户分开的东西合起来。
 */
object Slots {

    /** 合法的刻度：10 或 15，其它值一律当 15 */
    fun stepOf(granularity: Int): Int = if (granularity == 10) 10 else 15

    /** 一天多少格 */
    fun slotsPerDay(step: Int): Int = 1440 / step

    /** 第几格 → 落在第几小时（10 和 15 都能整除 60，所以一格不会跨小时） */
    fun hourOfSlot(slot: Int, step: Int): Int = (slot * step) / 60

    /** 第几格 → 这一小时里的第几分钟 */
    fun offsetOfSlot(slot: Int, step: Int): Int = (slot * step) % 60

    /** 某小时的某个分钟 → 它在当前刻度下的格子序号（当天 0..slotsPerDay-1） */
    fun slotOfMinute(minute: Int, step: Int): Int = minute / step

    // ---------------------------------------------------------------- 窗口

    /**
     * 这一小时里所有生效的窗口（**唯一出口**：`wins` 优先，否则退回旧的单窗口字段）。
     * 返回的列表按 `from` 升序，和桌面端 `hourWins()` 一致。
     */
    fun windowsOf(p: HourPlan): List<HourWin> {
        if (!p.on) return emptyList()
        if (p.wins.isNotEmpty()) {
            return p.wins
                .map { HourWin(it.from.coerceIn(0, 59), it.to.coerceIn(1, 60), it.seg) }
                .filter { it.to > it.from }
                .sortedBy { it.from }
        }
        val from = p.from.coerceIn(0, 59)
        // `to == 0` 只在一种情况下出现：老配置里这个字段整个缺失（serde 默认 0）。
        // 桌面端 `hour_end()` 把它当整点结束，这里必须一样——否则整小时会被当成
        // "只选到第 1 分钟"，升级一次就把排班清空。
        val to = if (p.to == 0) 60 else p.to.coerceIn(1, 60)
        if (to <= from) return emptyList()
        return listOf(HourWin(from, to, p.seg))
    }

    /**
     * 把窗口列表写回一小时。只剩一个窗口时收回 `wins`、只留 `from/to/seg`，
     * 避免配置无谓膨胀（桌面端 `ccSetHourWins` 也是这么做的）。
     */
    fun pack(wins: List<HourWin>, work: Int, brk: Int): HourPlan {
        val list = wins
            .map { HourWin(it.from.coerceIn(0, 59), it.to.coerceIn(1, 60), it.seg) }
            .filter { it.to > it.from }
            .sortedBy { it.from }
        if (list.isEmpty()) {
            return HourPlan(
                on = false,
                work = work.coerceIn(0, 60),
                brk = brk.coerceIn(0, 60),
                from = 0,
                to = 60,
                wins = emptyList(),
                seg = "",
            )
        }
        return HourPlan(
            on = true,
            work = work.coerceIn(0, 60),
            brk = brk.coerceIn(0, 60),
            // 旧字段记"总范围"，给只读旧字段的地方一个近似
            from = list.first().from,
            to = list.last().to,
            wins = if (list.size > 1) list else emptyList(),
            seg = list.first().seg,
        )
    }

    /** 相邻两段是否属于同一段（与桌面端 `ccSameSegId` 同义） */
    fun sameSeg(a: String?, b: String?): Boolean {
        val x = a.orEmpty()
        val y = b.orEmpty()
        if (x.isEmpty() && y.isEmpty()) return true      // 老数据：退回按连续性合并
        return x.isNotEmpty() && x == y
    }

    private var segSeq = 0

    /** 新段 id：只要求"同一毫秒内也不撞"，不做持久化解析 */
    fun newSegId(): String {
        segSeq += 1
        return "s" + System.currentTimeMillis().toString(36) + "_" + Integer.toString(segSeq, 36)
    }

    /**
     * 在 `[lo, hi)`（当天绝对分钟）里找**已经选中**的那段用过的 id。
     *
     * 用途：扩展一段已有安排时沿用它的 id，这样整体还是一段；
     * 区间里本来什么都没有就返回空字符串 = 新建一段。
     *
     * 注意只看区间**内部**：紧挨着另一段不算"同一段"，这正是"相邻不合并"的关键。
     * 而且必须按窗口判断，不能按小时——09:00–09:30 与 09:30–10:00 在同一小时里，
     * 按小时判断会让第二段"借用"第一段的 id，然后被合并。
     */
    fun segIdIn(day: List<HourPlan>, lo: Int, hi: Int): String {
        for (h in 0 until 24) {
            val hs = h * 60
            if (hi <= hs || lo >= hs + 60) continue
            for (w in windowsOf(day.getOrNull(h) ?: continue)) {
                val a = hs + w.from
                val b = hs + w.to
                if (b > lo && a < hi && w.seg.isNotEmpty()) return w.seg
            }
        }
        return ""
    }

    /**
     * 把 `[from, to)` 并进这一小时的窗口列表（桌面端 `ccWinsAfter` 的 `add`）。
     *
     * · 同一段相接 → 连起来；
     * · 不同段相接 → 各留各的（两条窗口）；
     * · 不同段重叠 → 新段覆盖中间，旧段两侧截断。
     */
    fun add(wins: List<HourWin>, from: Int, to: Int, seg: String): List<HourWin> {
        val a = from.coerceIn(0, 59)
        val b = to.coerceIn(1, 60)
        if (b <= a) return wins.sortedBy { it.from }

        var nf = a
        var nt = b
        var nseg = seg
        val out = mutableListOf<HourWin>()
        for (w in wins.sortedBy { it.from }) {
            val overlap = w.from < nt && w.to > nf
            val touching = w.to == nf || w.from == nt
            val same = sameSeg(w.seg, nseg)
            if (!overlap && !(touching && same)) {
                out += w
                continue
            }
            if (overlap && !same) {
                if (w.from < nf) out += HourWin(w.from, nf, w.seg)
                if (w.to > nt) out += HourWin(nt, w.to, w.seg)
                continue
            }
            nf = minOf(nf, w.from)
            nt = maxOf(nt, w.to)
            if (w.seg.isNotEmpty()) nseg = w.seg
        }
        out += HourWin(nf, nt, nseg)
        return out.sortedBy { it.from }
    }

    /** 从窗口列表里减去 `[from, to)`（**两侧都留**，一小时能存多段之后不需要只留较长一侧） */
    fun remove(wins: List<HourWin>, from: Int, to: Int): List<HourWin> {
        val a = from.coerceIn(0, 59)
        val b = to.coerceIn(1, 60)
        if (b <= a) return wins.sortedBy { it.from }
        val out = mutableListOf<HourWin>()
        for (w in wins.sortedBy { it.from }) {
            if (b <= w.from || a >= w.to) {
                out += w
                continue
            }
            if (w.from < a) out += HourWin(w.from, a, w.seg)
            if (w.to > b) out += HourWin(b, w.to, w.seg)
        }
        return out.sortedBy { it.from }
    }

    // ---------------------------------------------------------------- 时段块

    /**
     * 一天里的"块"：**同一段（同 seg）里连续或重叠的窗口并成一块**（绝对分钟，左闭右开）。
     *
     * 为什么需要这一层：数据还是按小时存的（一小时里可以有好几段），
     * 但用户眼里的"我 9 点到 12 点学习"是一整块。以前一格一格画，
     * 跨小时的同一段看起来像 3 个独立小方块，拖动也无从谈起。
     *
     * 三条规则（与桌面端 `ccSegs()` 同义）：
     *  · 同 seg 且**首尾相接或重叠** → 并成一块；
     *  · 不同 seg **重叠** → 先出现的那段占住重叠部分，后一段从它结束处开始
     *    （同一条时间轴上不能让两个段同时成立，否则锁机"停止本段"会不知道该停谁）；
     *  · 不同 seg 只是**紧邻** → 各是各的块（这正是"相邻不等于同一段"）。
     */
    data class Block(val seg: String, val startMin: Int, val endMin: Int) {
        val minutes: Int get() = endMin - startMin
    }

    fun blocks(day: List<HourPlan>): List<Block> {
        val raw = ArrayList<Block>()
        for (h in 0 until 24) {
            val p = day.getOrNull(h) ?: continue
            for (w in windowsOf(p)) raw += Block(w.seg, h * 60 + w.from, h * 60 + w.to)
        }
        raw.sortWith(compareBy({ it.startMin }, { it.endMin }))
        val out = ArrayList<Block>()
        for (b in raw) {
            val last = out.lastOrNull()
            when {
                last == null -> out += b
                sameSeg(last.seg, b.seg) && b.startMin <= last.endMin ->
                    out[out.size - 1] = last.copy(endMin = maxOf(last.endMin, b.endMin))
                // 不同段重叠：让先出现的占住重叠部分，剩下的一截另算
                b.startMin < last.endMin ->
                    if (b.endMin > last.endMin) out += Block(b.seg, last.endMin, b.endMin) else Unit
                else -> out += b
            }
        }
        return out
    }

    /** 某一分钟落在哪一块里（长按判定"这是不是一个已有块"用它） */
    fun blockAt(day: List<HourPlan>, minute: Int): Block? =
        blocks(day).firstOrNull { minute >= it.startMin && minute < it.endMin }

    /**
     * 用"块列表"重建一天。**所有块级编辑的唯一写出口**。
     *
     * 重建时每一小时的番茄参数保持原样（已选中的沿用自己记着的，空的用默认值），
     * 因为移动/拉伸只该改时间，不该顺手把 45/15 改成 50/10。
     */
    fun rebuild(day: List<HourPlan>, blocks: List<Block>, work: Int, brk: Int): List<HourPlan> {
        val sorted = blocks
            .map { Block(it.seg, it.startMin.coerceIn(0, 1440), it.endMin.coerceIn(0, 1440)) }
            .filter { it.endMin > it.startMin }
            .sortedBy { it.startMin }
        return (0 until 24).map { h ->
            val hs = h * 60
            val wins = sorted.mapNotNull { b ->
                if (b.startMin >= hs + 60 || b.endMin <= hs) null
                else HourWin(
                    from = (b.startMin - hs).coerceIn(0, 59),
                    to = (b.endMin - hs).coerceIn(1, 60),
                    seg = b.seg,
                )
            }
            val p = day.getOrNull(h) ?: HourPlan()
            val w = if (p.on) p.work else work
            val b = if (p.on) p.brk else brk
            pack(wins, w, b)
        }
    }

    /**
     * 给一个"没有段标识"的块补一个 id（老配置升级后第一次拖动它时用）。
     *
     * 块级操作都按 `seg` 定位，老数据（`seg` 为空）没法定位；补 id 时**只动这一块**，
     * 不碰其它块——按连续性合并老数据会把"两个碰巧相邻的独立安排"黏成一个，
     * 那正是用户当初报的 bug。
     */
    fun assignSeg(day: List<HourPlan>, block: Block, seg: String, work: Int, brk: Int): List<HourPlan> {
        if (block.seg.isNotEmpty()) return day
        val all = blocks(day).map {
            if (it.startMin == block.startMin && it.endMin == block.endMin && it.seg.isEmpty()) {
                Block(seg, it.startMin, it.endMin)
            } else {
                it
            }
        }
        return rebuild(day, all, work, brk)
    }

    /**
     * 把某一块的番茄节奏写到它现在覆盖的那些小时上。
     *
     * 为什么需要：番茄参数是**按小时**存的，而块会跨小时。整块搬到 10:00 之后，
     * 10 点那一格原本是空的（用默认 50/10），不补这一步，"45/15 的那一段"
     * 搬过去就变成了 50/10——用户只是挪了个位置，节奏不该变。
     *
     * 副作用说清楚：如果目标小时里还有另一块，它的节奏也会被改成这一块的。
     * 一小时只有一个 `work/brk`，这是数据结构决定的，不是这里偷懒。
     */
    private fun applyRhythm(
        day: List<HourPlan>,
        startMin: Int,
        endMin: Int,
        work: Int,
        brk: Int,
    ): List<HourPlan> {
        if (endMin <= startMin) return day
        val lo = (startMin / 60).coerceIn(0, 23)
        val hi = ((endMin - 1) / 60).coerceIn(0, 23)
        return day.mapIndexed { h, p ->
            if (h in lo..hi && p.on) p.copy(work = work, brk = brk) else p
        }
    }

    /** 把分钟对齐到刻度（四舍五入），用于拖动时的吸附 */
    fun snap(minute: Int, step: Int): Int {
        val st = stepOf(step)
        return ((minute + st / 2) / st) * st
    }

    /**
     * 整块平移 [deltaMin] 分钟。
     *
     * 边界与冲突（这里定死，界面上不再各判一套）：
     *  · 不越出当天 `00:00–24:00`；
     *  · 撞到相邻块就**停在它的边界上**，既不覆盖也不合并——
     *    自动合并只发生在"同段"之间，两段不同的安排粘在一起是错的；
     *  · 一点也动不了就原样返回（界面据此判定"顶到头了"）。
     */
    fun moveBlock(
        day: List<HourPlan>,
        seg: String,
        deltaMin: Int,
        work: Int,
        brk: Int,
    ): List<HourPlan> {
        if (deltaMin == 0) return day
        val all = blocks(day)
        val mine = all.filter { it.seg == seg }
        if (mine.isEmpty()) return day
        val others = all.filter { it.seg != seg }
        val first = mine.first().startMin
        val last = mine.last().endMin

        val prevEnd = others.filter { it.endMin <= first }.maxOfOrNull { it.endMin } ?: 0
        val nextStart = others.filter { it.startMin >= last }.minOfOrNull { it.startMin } ?: 1440
        val d = deltaMin
            .coerceAtLeast(maxOf(-first, prevEnd - first))
            .coerceAtMost(minOf(1440 - last, nextStart - last))
        if (d == 0) return day
        // 节奏跟着块走：取块起点那一小时的参数（用户手调过的那份）
        val src = day.getOrNull((first / 60).coerceIn(0, 23))
        val w = src?.work ?: work
        val b = src?.brk ?: brk
        val moved = mine.map { Block(it.seg, it.startMin + d, it.endMin + d) } + others
        val out = rebuild(day, moved, work, brk)
        return applyRhythm(out, first + d, last + d, w, b)
    }

    /**
     * 拖动一整块到 [targetStart]（已吸附刻度）。
     *
     * 与 [moveBlock] 的区别就在**跨过邻居**：
     *  · 落点没有越过任何块的"中心" → 还是自由平移（会在邻居边界处停住）；
     *  · 落点越过了某块的中心 → **重排**：这一块插到那块前面/后面，
     *    被影响的那一段（旧下标到新下标之间）按原顺序、原长度重新首尾排开。
     *
     * 为什么不是"push 邻居"：push 会把整天的窗口整体上移或下移
     * （03–04、04–05 里把后者拖到最前，会变成 02–04），用户丢掉了自己选的时段。
     * 重排则只是换顺序，总跨度不变——"把 04:00–05:00 拖到 03:00–04:00 之前"
     * 的正确结果就是 03–04 归它、原来那段挪到 04–05。
     *
     * 重排区间从**这一段最早的起点**重新排布，所以中间原有的空隙会被合上
     * （顺序变了，原来的"缝"属于被移动的那一块）。区间之外的块一秒都不动。
     */
    fun dragBlock(
        day: List<HourPlan>,
        seg: String,
        targetStart: Int,
        step: Int,
        work: Int,
        brk: Int,
    ): List<HourPlan> {
        val all = blocks(day)
        val i = all.indexOfFirst { it.seg == seg }
        if (i < 0) return day
        val me = all[i]
        val st = stepOf(step)
        val start = snap(targetStart, st).coerceIn(0, (1440 - me.minutes).coerceAtLeast(0))
        // 插入位置按"落点起点越过了几块的起点"来定，**不用中心点**：
        // 长度不同时中心点会骗人——把 2 小时的段往上拖，它的中心永远压不过
        // 上面那个 1 小时的段，于是"怎么拖都换不了位"（就是这次要修的现象）。
        //
        // 齐平时按方向决定：往上拖 → 排到它前面；往下拖 → 排到它后面。
        // 这样"拖到 03:00"与"拖到 04:00"两个动作都有确定结果。
        val movingUp = start < me.startMin
        val drop = all.indices.filter { it != i }.count { k ->
            val o = all[k]
            if (movingUp) o.startMin < start else o.startMin <= start
        }
        if (drop == i) {
            // 没有跨过任何块：维持原来的自由平移（仍会在邻居边界停住）
            return moveBlock(day, seg, start - me.startMin, work, brk)
        }
        val ordered = all.toMutableList()
        ordered.removeAt(i)
        ordered.add(drop, me)
        // 只重排"受影响的那一段"：它的起点和总长度都没变，
        // 所以外面的块（在它前面 / 后面）不可能被挤到
        val from = minOf(i, drop)
        val to = maxOf(i, drop)
        var cursor = all[from].startMin
        for (k in from..to) {
            val len = ordered[k].minutes
            ordered[k] = ordered[k].copy(startMin = cursor, endMin = cursor + len)
            cursor += len
        }
        return rebuild(day, ordered, work, brk)
    }

    /**
     * 拖块的上下边界改起止时间。
     *
     * `top = true` 改起点，否则改终点；[minute] 是拖到的位置（会被吸附到刻度）。
     * 约定：**至少保留一个刻度**的长度；起点不能越过上一块的结束，终点不能越过下一块的开始；
     * 起点最晚到 `终点 - 刻度`，终点最早到 `起点 + 刻度`。
     */
    fun resizeBlock(
        day: List<HourPlan>,
        seg: String,
        top: Boolean,
        minute: Int,
        step: Int,
        work: Int,
        brk: Int,
    ): List<HourPlan> {
        val all = blocks(day)
        val b = all.firstOrNull { it.seg == seg } ?: return day
        val others = all.filter { it.seg != seg }
        val st = stepOf(step)
        val m = snap(minute, st)
        if (top) {
            val prevEnd = others.filter { it.endMin <= b.startMin }.maxOfOrNull { it.endMin } ?: 0
            val ns = m.coerceIn(prevEnd, b.endMin - st)
            if (ns == b.startMin) return day
            return rebuild(day, others + b.copy(startMin = ns), work, brk)
        }
        val nextStart = others.filter { it.startMin >= b.endMin }.minOfOrNull { it.startMin } ?: 1440
        val ne = m.coerceIn(b.startMin + st, nextStart.coerceAtMost(1440))
        if (ne == b.endMin) return day
        return rebuild(day, others + b.copy(endMin = ne), work, brk)
    }

    /** 块的读法："09:00–12:00"（24:00 也能正确显示） */
    fun fmtBlock(b: Block): String {
        fun hm(m: Int): String {
            val mm = m.coerceIn(0, 1440)
            return "%02d:%02d".format(mm / 60, mm % 60)
        }
        return hm(b.startMin) + "–" + hm(b.endMin)
    }

    // ---------------------------------------------------------------- 涂格子

    /**
     * 涂一格。
     *
     * `segId` 由调用方给（一次拖动算一个 id），这样"从 9 点拖到 12 点"是**一段**，
     * 而不是 12 个各自独立的小段。为空时新建一个。
     *
     * `on` 时如果这一小时本来就选着一部分，沿用原来的番茄参数——
     * 多拖一格不该把手调过的 25/5 重置成默认值。
     */
    fun paintSlot(
        day: List<HourPlan>,
        slot: Int,
        step: Int,
        on: Boolean,
        work: Int,
        brk: Int,
        segId: String = "",
    ): List<HourPlan> {
        val h = hourOfSlot(slot, step)
        val off = offsetOfSlot(slot, step)
        return day.mapIndexed { i, p ->
            if (i != h) {
                p
            } else if (on) {
                val w = if (p.on) p.work else work
                val b = if (p.on) p.brk else brk
                val id = segId.ifEmpty { newSegId() }
                pack(add(windowsOf(p), off, off + step, id), w, b)
            } else {
                pack(remove(windowsOf(p), off, off + step), p.work, p.brk)
            }
        }
    }

    /** 拖选区间：从起点到当前格（**含两端**），与拖动方向无关 */
    fun dragRange(anchorSlot: Int, slot: Int): IntRange =
        minOf(anchorSlot, slot)..maxOf(anchorSlot, slot)

    /** 一整段连续格子涂成一样：全选 / 清空 / 按范围一次涂完（一整段共用一个 seg） */
    fun paintRange(
        day: List<HourPlan>,
        slots: IntRange,
        step: Int,
        on: Boolean,
        work: Int,
        brk: Int,
        segId: String = "",
    ): List<HourPlan> {
        var out = day
        val id = if (on) segId.ifEmpty { newSegId() } else ""
        for (s in slots) {
            out = paintSlot(out, s, step, on, work, brk, id)
        }
        return out
    }

    /** 整天涂成一样：全选 / 清空（整天算一段） */
    fun paintDay(day: List<HourPlan>, on: Boolean, work: Int, brk: Int, segId: String = ""): List<HourPlan> {
        val id = if (on) segId.ifEmpty { newSegId() } else ""
        return day.map { p ->
            if (on) pack(listOf(HourWin(0, 60, id)), work, brk)
            else pack(emptyList(), p.work, p.brk)
        }
    }

    // ---------------------------------------------------------------- 统计

    /**
     * 一周里最长的一块有多少分钟。
     *
     * 用途：强制模式的第二个确认框里写"一段最长约 N 分钟"——用户要签的是
     * "我可能被锁 N 分钟"，这个数字必须来自他自己的排班，不能是编的。
     */
    fun longestBlockMinutes(days: List<List<HourPlan>>): Int =
        days.maxOfOrNull { day -> blocks(day).maxOfOrNull { it.minutes } ?: 0 } ?: 0

    /** 这一天一共选中多少分钟 */
    fun dayMinutes(day: List<HourPlan>): Int = day.sumOf { p -> windowsOf(p).sumOf { it.to - it.from } }

    /** 这一小时选中的分钟数（画半格用） */
    fun hourMinutes(p: HourPlan): Int = windowsOf(p).sumOf { it.to - it.from }

    /** 某一分钟是否被选中（判定与画"当前时刻"线都用它） */
    fun covers(p: HourPlan, minute: Int): Boolean =
        windowsOf(p).any { minute >= it.from && minute < it.to }

    /** 当前这一分钟命中的窗口（判定"在时段内"用；找不到 = 不在时段内） */
    fun windowAt(p: HourPlan, minute: Int): HourWin? =
        windowsOf(p).firstOrNull { minute >= it.from && minute < it.to }

    /** "3 小时 20 分" / "3 h 20 min" 这种读法 */
    fun fmtMinutes(total: Int): String {
        val m = total.coerceAtLeast(0)
        // 以前这里写死中文：英文系统上「时段」页写着 "3 小时 20 分"，
        // 而同一个数字在锁机页是英文 —— 一个数、两种语言。
        return if (Loc.isEn) {
            if (m < 60) "$m min" else "${m / 60} h" + if (m % 60 == 0) "" else " ${m % 60} min"
        } else {
            if (m < 60) "$m 分钟" else "${m / 60} 小时" + if (m % 60 == 0) "" else " ${m % 60} 分"
        }
    }
}
