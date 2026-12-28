package com.qqqorange.kingoffocus.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.launch

/**
 * 统一的界面零件。
 *
 * 之前每个页面各写各的间距、字号、圆角，看起来像三个人做的。这里把它们收成一套：
 * 标题 18sp/半粗、卡片 18dp 圆角、内容 12dp 内边距、说明文字 11.5sp 次要色。
 * 改一次，所有页面一起变。
 */

val CardShape = RoundedCornerShape(18.dp)

/**
 * 页面大标题 + 一句说明。
 *
 * 说明文字默认只占两行，超出才给「展开」。
 *
 * 为什么：这些说明原本是给桌面写的，一条能写到七八十字。在 360dp 的手机上
 * 「自律时段」那条要占四行（实测 216px），首屏五分之一就没了 —— 而它是
 * **看一次就懂** 的操作提示，不该每次都占着地方。两行足以表达大意，
 * 想读全的点一下展开，不想读的一个字都不用看。
 *
 * 只有真的超过两行才出现「展开」按钮，短说明看起来和以前一样。
 */
@Composable
fun PageHeader(title: String, sub: String? = null) {
    var expanded by remember { mutableStateOf(false) }
    var canExpand by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxWidth().padding(bottom = 4.dp)) {
        Text(title, fontSize = 24.sp, fontWeight = FontWeight.Bold)
        if (!sub.isNullOrBlank()) {
            Spacer(Modifier.height(4.dp))
            Text(
                sub,
                fontSize = 12.sp,
                lineHeight = 17.sp,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = if (expanded) Int.MAX_VALUE else 2,
                overflow = TextOverflow.Ellipsis,
                onTextLayout = { r ->
                    // 双向同步，不能只置 true。
                    // 系统字号调小、或者进分屏后宽度变大，文字可能只占一行了 ——
                    // 这时按钮必须跟着消失，否则会留下一个点了没反应的「展开」。
                    // 展开状态下 lineCount 必然 > 2（本来就超两行才给的按钮），
                    // 所以这里不会把按钮误撤掉。
                    val over = r.hasVisualOverflow || r.lineCount > 2
                    if (over != canExpand) canExpand = over
                },
            )
            if (canExpand) {
                Text(
                    if (expanded) Loc.t("收起") else Loc.t("展开"),
                    fontSize = 11.5.sp,
                    fontWeight = FontWeight.Medium,
                    color = MaterialTheme.colorScheme.primary,
                    // clickable 放在 padding 外面：反过来的话，可点区域的 bounds
                    // 会从父级 padding 里"漏"出去（实测起点跑到 x=6，和标题差 36px）。
                    // 这样写既让触控区带上上下留白，又保持和标题左对齐。
                    modifier = Modifier
                        .clickable { expanded = !expanded }
                        .padding(top = 3.dp, bottom = 6.dp),
                )
            }
        }
    }
}

/** 小节标题 */
@Composable
fun SectionTitle(text: String) {
    Spacer(Modifier.height(10.dp))
    Text(
        text,
        fontSize = 12.sp,
        fontWeight = FontWeight.SemiBold,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.padding(start = 2.dp),
    )
}

/** 一张卡片：所有设置项都套在它里面，视觉上才成组 */
@Composable
fun Panel(
    modifier: Modifier = Modifier,
    content: @Composable androidx.compose.foundation.layout.ColumnScope.() -> Unit,
) {
    Card(
        modifier = modifier.fillMaxWidth(),
        shape = CardShape,
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface),
        elevation = CardDefaults.cardElevation(defaultElevation = 0.dp),
    ) {
        Column(Modifier.padding(horizontal = 14.dp, vertical = 12.dp), content = content)
    }
}

/** 开关说明短于这个字数就直接显示，超过就收进「?」（见 [ToggleRow]） */
private const val SUB_INLINE_MAX = 18

/**
 * 一行开关：左边标题+说明，右边 Switch。
 *
 * 说明分两级：短说明（≤ [SUB_INLINE_MAX] 字）直接显示；长说明收进标题旁的「?」，
 * 点一下展开 / 再点收起。原因和 [PageHeader] 一样——设置页原来每条开关下面都挂着
 * 两三行解释，十几条叠起来页面长得要滑三屏，「改一个开关」得先穿过一堆小字。
 * 解释没删，只是默认不占地方；而「?」明确摆在那里，想读的人知道去哪儿点。
 *
 * 触控区按 48dp 给足（外层负责点按、内层 20dp 圆点负责画），和统计页的小问号同一个做法。
 */
@Composable
fun ToggleRow(
    title: String,
    sub: String? = null,
    checked: Boolean,
    divider: Boolean = false,
    onChange: (Boolean) -> Unit,
) {
    if (divider) HLine()
    val longSub = !sub.isNullOrBlank() && sub.length > SUB_INLINE_MAX
    var showSub by remember(sub) { mutableStateOf(false) }
    Row(
        Modifier.fillMaxWidth().padding(vertical = if (longSub) 4.dp else 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(title, fontSize = 14.sp, modifier = Modifier.weight(1f, fill = false))
                if (longSub) {
                    Box(
                        Modifier
                            .size(48.dp)
                            .clickable { showSub = !showSub },
                        contentAlignment = Alignment.CenterStart,
                    ) {
                        Box(
                            Modifier
                                .size(20.dp)
                                .background(
                                    MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.45f),
                                    CircleShape,
                                ),
                            contentAlignment = Alignment.Center,
                        ) {
                            Text(
                                "?",
                                fontSize = 11.sp,
                                fontWeight = FontWeight.Medium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
            }
            if (!sub.isNullOrBlank() && (!longSub || showSub)) {
                Spacer(Modifier.height(2.dp))
                Text(
                    sub,
                    fontSize = 11.sp,
                    lineHeight = 15.sp,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        Spacer(Modifier.width(8.dp))
        Switch(checked = checked, onCheckedChange = onChange)
    }
}

/**
 * 底部抽屉（Material3 ModalBottomSheet 的统一封装）。
 *
 * 什么时候用它、什么时候还用 AlertDialog：
 *  - **表单 / 选择 / 一组动作**（重命名、每天的操作、编辑规则、套用确认、报告存档）→ 抽屉。
 *    手机是拇指操作，弹窗悬在屏幕中央、按钮贴底，单手够不着；抽屉贴着拇指和键盘，
 *    下滑即可关，输入框弹起键盘时整块跟着上移（[imePadding]）。
 *  - **破坏性确认**（清空、重置、删除、合并/覆盖）→ 仍然 AlertDialog。那种必须停下来
 *    看清再点的操作，居中、小、挡视线反而是优点，不该做得太顺手。
 *
 * content 拿到一个 `close`：走完收起动画再回调 onDismiss，直接删节点会"啪"一下消失。
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AppSheet(
    title: String? = null,
    onDismiss: () -> Unit,
    content: @Composable ColumnScope.(close: () -> Unit) -> Unit,
) {
    val state = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val scope = rememberCoroutineScope()
    val close: () -> Unit = {
        scope.launch {
            runCatching { state.hide() }
            onDismiss()
        }
    }
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = state,
        shape = RoundedCornerShape(topStart = 20.dp, topEnd = 20.dp),
        containerColor = MaterialTheme.colorScheme.surface,
    ) {
        Column(
            Modifier
                .fillMaxWidth()
                .imePadding()
                .padding(horizontal = 18.dp)
                .padding(bottom = 20.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            if (!title.isNullOrBlank()) {
                Text(title, fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
            }
            content(close)
        }
    }
}

/** 抽屉里撑满一行的大按钮（主操作实心，次操作描边），拇指友好 */
@Composable
fun SheetButton(
    text: String,
    primary: Boolean = true,
    enabled: Boolean = true,
    color: Color? = null,
    modifier: Modifier = Modifier,
    onClick: () -> Unit,
) {
    val mod = modifier.fillMaxWidth()
    if (primary && color == null) {
        Button(onClick = onClick, enabled = enabled, modifier = mod) { Text(text, fontSize = 14.sp) }
    } else if (primary) {
        Button(
            onClick = onClick,
            enabled = enabled,
            modifier = mod,
            colors = androidx.compose.material3.ButtonDefaults.buttonColors(containerColor = color!!),
        ) { Text(text, fontSize = 14.sp) }
    } else {
        OutlinedButton(onClick = onClick, enabled = enabled, modifier = mod) { Text(text, fontSize = 14.sp) }
    }
}

/** 一行数值调节：− 值 + */
@Composable
fun Stepper(
    title: String,
    value: Int,
    min: Int,
    max: Int,
    unit: String,
    step: Int = 1,
    enabled: Boolean = true,
    onChange: (Int) -> Unit,
) {
    Row(
        Modifier.fillMaxWidth().padding(vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            title,
            Modifier.weight(1f),
            fontSize = 14.sp,
            color = if (enabled) MaterialTheme.colorScheme.onSurface
            else MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.5f),
        )
        StepBtn("−", enabled) { onChange((value - step).coerceIn(min, max)) }
        Text(
            "$value$unit",
            fontSize = 13.sp,
            // 原来是死宽 64dp：「1440 分钟」这种四位数 + 两个字正好顶满，
            // 系统字号放大一点就被截。给个下限让它自己长，文字永远完整。
            modifier = Modifier.widthIn(min = 64.dp).padding(horizontal = 4.dp),
            textAlign = androidx.compose.ui.text.style.TextAlign.Center,
        )
        StepBtn("+", enabled) { onChange((value + step).coerceIn(min, max)) }
    }
}

@Composable
private fun StepBtn(label: String, enabled: Boolean = true, onClick: () -> Unit) {
    Box(
        // 触控目标按 Material 的 48dp 下限来：这两颗是「调时长」这种要连点的按钮，
        // 30dp 时按得中但按不准，误触一次就多一分钟。48dp 视觉上略大，但连点稳得多。
        Modifier
            .size(48.dp)
            .background(
                MaterialTheme.colorScheme.surfaceVariant.copy(alpha = if (enabled) 1f else 0.45f),
                CircleShape,
            )
            .clickable(enabled = enabled) { onClick() },
        contentAlignment = Alignment.Center,
    ) {
        Text(label, fontSize = 17.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/** 细分割线 */
@Composable
fun HLine() {
    Box(
        Modifier
            .fillMaxWidth()
            .height(1.dp)
            .background(MaterialTheme.colorScheme.surfaceVariant),
    )
}

/** 状态小胶囊 */
@Composable
fun Pill(text: String, color: Color = MaterialTheme.colorScheme.primary) {
    Box(
        Modifier
            .background(color.copy(alpha = 0.14f), RoundedCornerShape(999.dp))
            .padding(horizontal = 9.dp, vertical = 3.dp),
    ) {
        Text(text, fontSize = 10.5.sp, color = color, fontWeight = FontWeight.Medium)
    }
}

/** 一行"标签 — 值" */
@Composable
fun RowScope.KV(label: String, value: String, valueColor: Color = MaterialTheme.colorScheme.onSurface) {
    Column(Modifier.weight(1f)) {
        Text(label, fontSize = 10.5.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Spacer(Modifier.height(2.dp))
        Text(value, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, color = valueColor)
    }
}

/** 空状态 */
@Composable
fun EmptyHint(text: String) {
    Column(
        Modifier.fillMaxWidth().padding(vertical = 22.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(text, fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/** 一行：左侧文字 + 右侧次要文字（不可点） */
@Composable
fun InfoRow(label: String, value: String) {
    Row(
        Modifier.fillMaxWidth().padding(vertical = 6.dp),
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Text(label, fontSize = 12.5.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Text(value, fontSize = 12.5.sp, fontWeight = FontWeight.Medium)
    }
}
