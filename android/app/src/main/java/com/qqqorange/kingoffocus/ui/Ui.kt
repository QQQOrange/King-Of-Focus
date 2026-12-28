package com.qqqorange.kingoffocus.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.launch

/**
 * 统一的界面零件。
 *
 * 所有页面只从这里取样式：字号走 [KofType]、间距走 [KofSpace]、圆角走 [KofRadius]、
 * 颜色走 MaterialTheme 的角色 + [KofColors] 的语义色。页面里不再出现散写的
 * `fontSize = 12.sp`、`RoundedCornerShape(KofRadius.control)`、`Color(0xFF3FBF7F)`。
 * 改一次，全应用一起变。
 */

/** 卡片圆角（18dp），保留旧名字以便各页继续引用 */
val CardShape = RoundedCornerShape(KofRadius.card)

/**
 * 页面容器：所有一级页面、二级页面都用它。
 *
 * 之前五个 tab 是 `padding(horizontal = 14.dp, vertical = 12.dp)`，分心页/周复盘是
 * `vertical = 8.dp`，向导是 `18.dp / 16.dp` —— 切 tab 时正文的左边缘会左右跳 2~4dp，
 * 卡片间距也从 8 到 10 不等。现在统一成 16/12 的 4dp 网格 + 12dp 分组间距，
 * 整页只滚一层（不再出现"内层滚动和外层滚动打架"）。
 */
@Composable
fun ScreenColumn(
    modifier: Modifier = Modifier,
    scroll: ScrollState = rememberScrollState(),
    content: @Composable ColumnScope.() -> Unit,
) {
    Column(
        modifier
            .fillMaxSize()
            .verticalScroll(scroll)
            .padding(horizontal = KofSpace.pageH, vertical = KofSpace.pageV),
        verticalArrangement = Arrangement.spacedBy(KofSpace.gap),
        content = content,
    )
}

/**
 * 页面大标题 + 一句说明。
 *
 * 说明文字默认只占两行，超出才给「展开」。
 *
 * 为什么：这些说明原本是给桌面写的，一条能写到七八十字。在 360dp 的手机上
 * 「自律时段」那条要占四行，首屏五分之一就没了 —— 而它是**看一次就懂** 的
 * 操作提示，不该每次都占着地方。两行足以表达大意，想读全的点一下展开。
 *
 * 只有真的超过两行才出现「展开」按钮，短说明看起来和以前一样。
 */
@Composable
fun PageHeader(title: String, sub: String? = null) {
    var expanded by remember { mutableStateOf(false) }
    var canExpand by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxWidth()) {
        Text(
            title,
            fontSize = KofType.page,
            fontWeight = FontWeight.Bold,
            letterSpacing = (-0.3).sp,
            lineHeight = 30.sp,
        )
        if (!sub.isNullOrBlank()) {
            Spacer(Modifier.height(KofSpace.xs))
            Text(
                sub,
                fontSize = KofType.label,
                lineHeight = 17.sp,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = if (expanded) Int.MAX_VALUE else 2,
                overflow = TextOverflow.Ellipsis,
                onTextLayout = { r ->
                    // 双向同步，不能只置 true。
                    // 系统字号调小、或者进分屏后宽度变大，文字可能只占一行了 ——
                    // 这时按钮必须跟着消失，否则会留下一个点了没反应的「展开」。
                    val over = r.hasVisualOverflow || r.lineCount > 2
                    if (over != canExpand) canExpand = over
                },
            )
            if (canExpand) {
                Text(
                    if (expanded) Loc.t("收起") else Loc.t("展开"),
                    fontSize = KofType.sub,
                    fontWeight = FontWeight.Medium,
                    color = MaterialTheme.colorScheme.primary,
                    // clickable 放在 padding 外面：反过来可点区域的 bounds 会从父级
                    // padding 里"漏"出去，和标题错位。这样既带上留白又保持左对齐。
                    modifier = Modifier
                        .clickable { expanded = !expanded }
                        .padding(top = 2.dp, bottom = 4.dp, end = 8.dp),
                )
            }
        }
    }
}

/** 二级整页的顶栏：返回箭头 + 标题 + 右侧插槽（分心页的待处理胶囊、周复盘的计数等） */
@Composable
fun BackHeader(
    title: String,
    onBack: () -> Unit,
    trailing: @Composable RowScope.() -> Unit = {},
) {
    Box(Modifier.fillMaxWidth().heightIn(min = 48.dp)) {
        // 返回键：48dp 热区贴左边，箭头视觉位置和页面留白对齐
        Box(
            Modifier
                .align(Alignment.CenterStart)
                .offset(x = (-12).dp)
                .size(48.dp)
                .clip(CircleShape)
                .clickable(onClick = onBack),
            contentAlignment = Alignment.Center,
        ) {
            Text(
                "‹",
                fontSize = 30.sp,
                fontWeight = FontWeight.Medium,
                color = MaterialTheme.colorScheme.onSurface,
                modifier = Modifier.padding(bottom = 4.dp),
            )
        }
        Row(
            Modifier.align(Alignment.CenterStart).fillMaxWidth().padding(start = 36.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                title,
                fontSize = KofType.headline,
                fontWeight = FontWeight.Bold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            trailing()
        }
    }
}

/** 小节标题：比正文小一号、次要色、略缩进，作为卡片组的分隔 */
@Composable
fun SectionTitle(text: String) {
    Text(
        text,
        fontSize = KofType.label,
        fontWeight = FontWeight.SemiBold,
        letterSpacing = 0.3.sp,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.padding(start = 4.dp, top = 4.dp),
    )
}

/**
 * 一张卡片：所有设置项都套在它里面，视觉上才成组。
 *
 * 浅色模式下白卡片压在 #F6F8FB 底上原本没有边界（只能靠阴影，而阴影在扁平风格里
 * 又被关掉了），所以补一条 1dp 的 outlineVariant 发丝线；深色模式下它是几乎看不见的，
 * 只用来把卡片和背景分开。
 */
@Composable
fun Panel(
    modifier: Modifier = Modifier,
    content: @Composable ColumnScope.() -> Unit,
) {
    Surface(
        modifier = modifier.fillMaxWidth(),
        shape = CardShape,
        color = MaterialTheme.colorScheme.surface,
        border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
    ) {
        Column(Modifier.padding(horizontal = 16.dp, vertical = 14.dp), content = content)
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
    enabled: Boolean = true,
    onChange: (Boolean) -> Unit,
) {
    if (divider) HLine()
    val longSub = !sub.isNullOrBlank() && sub.length > SUB_INLINE_MAX && enabled
    var showSub by remember(sub) { mutableStateOf(false) }
    val cs = MaterialTheme.colorScheme
    Row(
        Modifier.fillMaxWidth().padding(vertical = if (longSub) 4.dp else 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    title,
                    fontSize = KofType.body,
                    color = if (enabled) cs.onSurface else cs.onSurfaceVariant.copy(alpha = 0.5f),
                    modifier = Modifier.weight(1f, fill = false),
                )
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
                                .background(cs.surfaceVariant.copy(alpha = 0.45f), CircleShape),
                            contentAlignment = Alignment.Center,
                        ) {
                            Text(
                                "?",
                                fontSize = KofType.sub,
                                fontWeight = FontWeight.Medium,
                                color = cs.onSurfaceVariant,
                            )
                        }
                    }
                }
            }
            if (!sub.isNullOrBlank() && (!longSub || showSub)) {
                Spacer(Modifier.height(2.dp))
                Text(
                    sub,
                    fontSize = KofType.sub,
                    lineHeight = 15.sp,
                    color = cs.onSurfaceVariant,
                )
            }
        }
        Spacer(Modifier.width(KofSpace.sm))
        Switch(checked = checked, onCheckedChange = onChange, enabled = enabled)
    }
}

/**
 * 分段选择器：一组互斥选项（周/月视图、今天/本周、模式三选一、一周七天…）。
 *
 * 以前这同一个东西在 6 个页面里画了 6 遍，每处圆角、底色、选中态都不一样：
 * 有的 `OutlinedButton` 前面加个「●」，有的是 10dp 圆角块 + 描边，有的只有底色。
 * 现在统一成一个带底槽的分段控件：外层 surfaceVariant 槽 + 选中项着主色淡底与描边，
 * 整条高 48dp，单手点得中。
 */
@Composable
fun <T> Segmented(
    options: List<Pair<T, String>>,
    selected: T,
    onSelect: (T) -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    accent: Color? = null,
    /** 个别分段有自己的语义色（例如「做完了」绿、「没做成」红），按值给色 */
    tintOf: ((T) -> Color)? = null,
) {
    val cs = MaterialTheme.colorScheme
    Row(
        modifier
            .fillMaxWidth()
            .background(cs.surfaceVariant.copy(alpha = 0.55f), RoundedCornerShape(KofRadius.panel))
            .padding(3.dp),
        horizontalArrangement = Arrangement.spacedBy(3.dp),
    ) {
        options.forEach { (value, label) ->
            val on = value == selected
            val tint = tintOf?.invoke(value) ?: accent ?: cs.primary
            Box(
                Modifier
                    .weight(1f)
                    .heightIn(min = 42.dp)
                    .clip(RoundedCornerShape(KofRadius.control))
                    .background(if (on) tint.copy(alpha = 0.18f) else Color.Transparent)
                    .border(
                        1.dp,
                        if (on) tint.copy(alpha = 0.6f) else Color.Transparent,
                        RoundedCornerShape(KofRadius.control),
                    )
                    .clickable(enabled = enabled) { onSelect(value) }
                    .padding(horizontal = 6.dp, vertical = 8.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    label,
                    fontSize = KofType.label,
                    fontWeight = if (on) FontWeight.SemiBold else FontWeight.Normal,
                    color = if (on) tint else cs.onSurfaceVariant.copy(alpha = if (enabled) 1f else 0.5f),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    textAlign = TextAlign.Center,
                )
            }
        }
    }
}

/**
 * 勾选框：48dp 热区 + 20dp 方框（6dp 圆角）。
 *
 * 原来分心清单里是 17dp 的框贴在行首，向导里是 18dp，点歪就变成"点了没反应"；
 * 现在统一成 48dp 热区，行高自然到 48dp，也符合 Material 的最小触控尺寸。
 */
@Composable
fun CheckMark(
    checked: Boolean,
    onToggle: (Boolean) -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    tint: Color? = null,
    onTint: Color? = null,
) {
    val cs = MaterialTheme.colorScheme
    val onColor = tint ?: cs.primary
    val markColor = onTint ?: cs.onPrimary
    val shape = RoundedCornerShape(KofRadius.check)
    Box(
        modifier.size(48.dp).clip(CircleShape).clickable(enabled = enabled) { onToggle(!checked) },
        contentAlignment = Alignment.Center,
    ) {
        Box(
            Modifier
                .size(20.dp)
                .clip(shape)
                .background(if (checked) onColor else Color.Transparent)
                .border(1.5.dp, if (checked) onColor else cs.outline, shape),
            contentAlignment = Alignment.Center,
        ) {
            if (checked) {
                Text("✓", fontSize = KofType.label, fontWeight = FontWeight.Bold, color = markColor)
            }
        }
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
                .padding(horizontal = 20.dp)
                .padding(bottom = 20.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            if (!title.isNullOrBlank()) {
                Text(
                    title,
                    fontSize = KofType.section,
                    fontWeight = FontWeight.SemiBold,
                    modifier = Modifier.padding(bottom = 2.dp),
                )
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
    val mod = modifier.fillMaxWidth().heightIn(min = 48.dp)
    if (primary && color == null) {
        Button(onClick = onClick, enabled = enabled, modifier = mod) {
            Text(text, fontSize = KofType.body)
        }
    } else if (primary) {
        Button(
            onClick = onClick,
            enabled = enabled,
            modifier = mod,
            colors = androidx.compose.material3.ButtonDefaults.buttonColors(containerColor = color!!),
        ) {
            Text(text, fontSize = KofType.body)
        }
    } else {
        OutlinedButton(onClick = onClick, enabled = enabled, modifier = mod) {
            Text(text, fontSize = KofType.body)
        }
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
            fontSize = KofType.body,
            color = if (enabled) MaterialTheme.colorScheme.onSurface
            else MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.5f),
        )
        StepBtn("−", enabled) { onChange((value - step).coerceIn(min, max)) }
        Text(
            "$value$unit",
            fontSize = KofType.bodySm,
            fontWeight = FontWeight.Medium,
            // 原来是死宽 64dp：「1440 分钟」这种四位数 + 两个字正好顶满，
            // 系统字号放大一点就被截。给个下限让它自己长，文字永远完整。
            modifier = Modifier.widthIn(min = 64.dp).padding(horizontal = 4.dp),
            textAlign = TextAlign.Center,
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
            .clip(CircleShape)
            .background(
                MaterialTheme.colorScheme.surfaceVariant.copy(alpha = if (enabled) 1f else 0.45f),
            )
            .clickable(enabled = enabled) { onClick() },
        contentAlignment = Alignment.Center,
    ) {
        Text(
            label,
            fontSize = KofType.section,
            fontWeight = FontWeight.Medium,
            color = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = if (enabled) 1f else 0.45f),
        )
    }
}

/** 细分割线 */
@Composable
fun HLine() {
    Box(
        Modifier
            .fillMaxWidth()
            .height(1.dp)
            .background(MaterialTheme.colorScheme.outlineVariant),
    )
}

/** 状态小胶囊 */
@Composable
fun Pill(text: String, color: Color = MaterialTheme.colorScheme.primary) {
    Box(
        Modifier
            .background(color.copy(alpha = 0.14f), RoundedCornerShape(KofRadius.pill))
            .padding(horizontal = 10.dp, vertical = 3.dp),
    ) {
        Text(text, fontSize = KofType.sub, color = color, fontWeight = FontWeight.Medium)
    }
}

/** 一行"标签 — 值" */
@Composable
fun RowScope.KV(label: String, value: String, valueColor: Color = MaterialTheme.colorScheme.onSurface) {
    Column(Modifier.weight(1f)) {
        Text(label, fontSize = KofType.sub, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Spacer(Modifier.height(2.dp))
        Text(value, fontSize = KofType.body, fontWeight = FontWeight.SemiBold, color = valueColor)
    }
}

/** 空状态 */
@Composable
fun EmptyHint(text: String) {
    Column(
        Modifier.fillMaxWidth().padding(vertical = 20.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(text, fontSize = KofType.bodySm, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
    }
}

/** 一行：左侧文字 + 右侧次要文字（不可点） */
@Composable
fun InfoRow(label: String, value: String) {
    Row(
        Modifier.fillMaxWidth().padding(vertical = 6.dp),
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Text(label, fontSize = KofType.bodySm, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Spacer(Modifier.width(KofSpace.sm))
        Text(value, fontSize = KofType.bodySm, fontWeight = FontWeight.Medium, textAlign = TextAlign.End, modifier = Modifier.weight(1f, fill = false))
    }
}
