package com.qqqorange.kingoffocus

import android.content.Context
import android.content.Intent
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.qqqorange.kingoffocus.data.AppInfo
import com.qqqorange.kingoffocus.ui.AppSheet
import com.qqqorange.kingoffocus.ui.CheckMark
import com.qqqorange.kingoffocus.ui.KofType
import com.qqqorange.kingoffocus.ui.Loc
import com.qqqorange.kingoffocus.ui.SheetButton

/**
 * 选应用。
 *
 * 从居中的 AlertDialog 换成底部抽屉：列表最长要滚几百个应用，抽屉能占满大半屏，
 * 搜索框吸在顶部、确认按钮贴着拇指，键盘弹起时整块上移；旧的对话框只有 360dp 固定高度，
 * 左右还各被掐掉 48dp，长包名和中文名都容易被截断。
 */
@Composable
internal fun AppPickerDialog(selected: List<String>, onDismiss: () -> Unit, onConfirm: (List<String>) -> Unit) {
    val ctx = LocalContext.current
    val apps = remember { loadLaunchableApps(ctx) }
    var query by remember { mutableStateOf("") }
    val picked = remember { mutableStateOf(selected.toSet()) }
    val shown = apps.filter {
        query.isBlank() || it.label.contains(query, ignoreCase = true) || it.pkg.contains(query, ignoreCase = true)
    }
    AppSheet(
        title = Loc.p(
            "Choose apps · ${picked.value.size} selected",
            "选择应用 · 已选 ${picked.value.size} 个",
        ),
        onDismiss = onDismiss,
    ) { close ->
        OutlinedTextField(
            value = query,
            onValueChange = { query = it },
            placeholder = { Text(Loc.t("搜索"), fontSize = KofType.body) },
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
        )
        if (shown.isEmpty()) {
            Text(
                Loc.p("No app matches “$query”", "没有匹配「$query」的应用"),
                fontSize = KofType.bodySm,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(vertical = 20.dp),
            )
        } else {
            LazyColumn(Modifier.fillMaxWidth().heightIn(max = 380.dp)) {
                items(shown, key = { it.pkg }) { a ->
                    val on = a.pkg in picked.value
                    Row(
                        Modifier
                            .fillMaxWidth()
                            .clickable {
                                picked.value = if (on) picked.value - a.pkg else picked.value + a.pkg
                            }
                            .heightIn(min = 48.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        CheckMark(
                            checked = on,
                            onToggle = { v ->
                                picked.value = if (v) picked.value + a.pkg else picked.value - a.pkg
                            },
                        )
                        Spacer(Modifier.width(4.dp))
                        Column(Modifier.weight(1f)) {
                            Text(a.label, fontSize = KofType.body, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            Text(
                                a.pkg,
                                fontSize = KofType.caption,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                }
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            SheetButton(Loc.t("取消"), primary = false, modifier = Modifier.weight(1f)) { close() }
            SheetButton(
                Loc.p("OK (${picked.value.size})", "确定（${picked.value.size}）"),
                modifier = Modifier.weight(1f),
            ) {
                // 先收起抽屉再回调，避免列表在幕布后面"跳"一下
                val result = picked.value.toList()
                onConfirm(result)
                close()
            }
        }
    }
}

/** 只列有启动图标的应用：系统组件、服务类包名对"自律"没有意义 */
internal fun loadLaunchableApps(ctx: Context): List<AppInfo> {
    val pm = ctx.packageManager
    val intent = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
    return runCatching {
        pm.queryIntentActivities(intent, 0)
            .mapNotNull { ri ->
                val pkg = ri.activityInfo?.packageName ?: return@mapNotNull null
                if (pkg == ctx.packageName) return@mapNotNull null
                AppInfo(pkg, ri.loadLabel(pm).toString())
            }
            .distinctBy { it.pkg }
            .sortedBy { it.label }
    }.getOrDefault(emptyList())
}
