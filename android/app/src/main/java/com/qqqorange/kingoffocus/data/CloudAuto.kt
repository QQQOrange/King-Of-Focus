package com.qqqorange.kingoffocus.data

import android.content.Context
import android.os.Build
import com.qqqorange.kingoffocus.appVersion
import com.qqqorange.kingoffocus.ui.Loc

/**
 * 自动备份 —— 「同步」里省事的那一半。
 *
 * 手动上传能让两台设备互通，但每次改完都要记得点一次，实际用起来就会漏。
 * 这里的做法刻意保守：
 *
 * - **只在回到应用时**试（`onResume`），不做后台定时网络请求——省电，也不会
 *   在用户不知情时反复写网盘；
 * - 距上次尝试不足 10 分钟就跳过；
 * - 云端那份的**名字时间戳**已经不早于本机 `updatedAt` 时跳过（没有改动就不传）；
 * - 固定覆盖 `kof-auto-android.kofbak`，**不堆积**——自动备份多了只会让人
 *   分不清哪份能用；
 * - 失败原因写回 `cloud.lastStatus`，界面上能看见，而不是静默失败。
 */
object CloudAuto {

    /** 两次尝试之间的最小间隔 */
    private const val MIN_GAP_MS = 10 * 60_000L

    @Volatile
    private var lastTry = 0L

    fun maybeUpload(ctx: Context) {
        val cfg = Store.current
        if (!cfg.cloud.enabled || !cfg.cloud.auto) return
        // 地址恒有值（空 = 默认），这里只看账号：
        // 匿名 PUT 到默认目录只会一次次 401，那就别每 10 分钟试一次。
        if (cfg.cloud.user.isBlank()) return
        val now = System.currentTimeMillis()
        if (now - lastTry < MIN_GAP_MS) return
        lastTry = now

        val app = ctx.applicationContext
        Thread {
            // 成败要**显式**带出来，不能靠回读提示语判断。
            // 以前写的是 `msg.startsWith("已")` —— 英文界面下提示语是
            // "Auto-backed up (...)"，这个前缀永远不成立，于是英文用户的
            // 「上次同步时间」永远停在旧值，界面一直显示"很久没同步"。
            // 顺手把（ ）统一成半角：英文串里拼全角右括号，看着像乱码。
            val result: Pair<Boolean, String>? = runCatching {
                val cur = Store.current
                val list = (CloudSync.list(cur.cloud) as? CloudSync.Outcome.Ok)?.entries.orEmpty()
                val remote = list.firstOrNull { it.name == CloudSync.AUTO_NAME }
                // 云端那份已经是这次改动之后的了 → 没有新东西可传。
                // 自动备份是固定文件名（不带时间戳），`remote.at` 恒为 0，
                // 以前拿它和 updatedAt 比，条件永远不成立 → 每次回到应用都重传。
                // 现在改用「文件名时间 → 服务器 Last-Modified」判新鲜度。
                val remoteAt = remote?.let { CloudSync.freshAt(it) } ?: 0L
                if (remote != null && remoteAt > 0 && remoteAt >= cur.updatedAt) {
                    null
                } else {
                    val doc = Portable.toDoc(cur, Build.MODEL ?: "Android", appVersion(app))
                    val body = Portable.seal(Portable.render(doc), cur.backup.password)
                    when (val r = CloudSync.put(cur.cloud, CloudSync.AUTO_NAME, body)) {
                        is CloudSync.Outcome.Err -> false to r.message
                        is CloudSync.Outcome.Ok ->
                            true to Loc.p("Auto-backed up (${stamp()})", "已自动备份（${stamp()}）")
                    }
                }
            }.getOrElse {
                false to Loc.p(
                    "Auto backup failed: ${it.message ?: "unknown error"}",
                    "自动备份失败：${it.message ?: "未知错误"}",
                )
            }

            if (result != null) {
                val (ok, msg) = result
                // 安静写回：不改 updatedAt。用 Store.update 会把本地时间戳顶到"现在"，
                // 下一次判定又变成"有改动"，等于永远重复上传。
                Store.updateQuiet { c ->
                    c.copy(
                        cloud = c.cloud.copy(
                            lastStatus = msg,
                            lastSync = if (ok) System.currentTimeMillis() / 1000 else c.cloud.lastSync,
                        ),
                    )
                }
            }
        }.start()
    }

    private fun stamp(): String =
        java.text.SimpleDateFormat("MM-dd HH:mm", java.util.Locale.US)
            .format(java.util.Date())
}
