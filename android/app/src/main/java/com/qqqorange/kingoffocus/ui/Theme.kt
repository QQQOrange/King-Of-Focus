package com.qqqorange.kingoffocus.ui

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/*
 * 主题：一套 token 管全部颜色、字号、圆角。
 *
 * 之前只有 colorScheme 的 8 个角色，其余（secondaryContainer / error / errorContainer /
 * outline / surfaceContainer…）全落到 Material3 默认的紫色系上：底部导航的选中指示器、
 * 对话框底色、被禁用的开关、字段描边和这里定义的蓝 + 金完全不是一套颜色。
 * 现在把这些角色一次性补齐，Material 组件不用再逐个传色就能和品牌一致。
 */

// 品牌：冷静的蓝 + 近黑底（与桌面端同源）
private val Blue = Color(0xFF4D8DFF)
private val BlueDeep = Color(0xFF2F6BD8)
private val Gold = Color(0xFFFFBE5A)
private val GoldDeep = Color(0xFF9A6B12)

private val Dark = darkColorScheme(
    primary = Blue,
    onPrimary = Color(0xFF08111F),
    primaryContainer = Color(0xFF1B3358),
    onPrimaryContainer = Color(0xFFCFE3FF),
    secondary = Gold,
    onSecondary = Color(0xFF2B1B00),
    secondaryContainer = Color(0xFF3A2A0C),
    onSecondaryContainer = Color(0xFFFFE2B8),
    tertiary = Color(0xFF7FB4FF),
    onTertiary = Color(0xFF06203F),
    background = Color(0xFF0B0E11),
    onBackground = Color(0xFFE7ECF3),
    surface = Color(0xFF141920),
    onSurface = Color(0xFFE7ECF3),
    surfaceVariant = Color(0xFF1C232C),
    onSurfaceVariant = Color(0xFF9AA6B5),
    surfaceTint = Blue,
    surfaceContainerLowest = Color(0xFF0E1216),
    surfaceContainerLow = Color(0xFF141920),
    surfaceContainer = Color(0xFF171D24),
    surfaceContainerHigh = Color(0xFF1C232C),
    surfaceContainerHighest = Color(0xFF222A34),
    inverseSurface = Color(0xFFE7ECF3),
    inverseOnSurface = Color(0xFF151A20),
    inversePrimary = BlueDeep,
    error = Color(0xFFFF7B7B),
    onError = Color(0xFF2B0505),
    errorContainer = Color(0xFF4A1616),
    onErrorContainer = Color(0xFFFFD9D9),
    outline = Color(0xFF33404E),
    outlineVariant = Color(0xFF232C37),
    scrim = Color(0xFF000000),
)

private val Light = lightColorScheme(
    primary = BlueDeep,
    onPrimary = Color.White,
    primaryContainer = Color(0xFFD8E6FF),
    onPrimaryContainer = Color(0xFF0B2A5B),
    secondary = GoldDeep,
    onSecondary = Color.White,
    secondaryContainer = Color(0xFFFFE6BF),
    onSecondaryContainer = Color(0xFF3A2600),
    tertiary = Color(0xFF2F6BD8),
    onTertiary = Color.White,
    background = Color(0xFFF6F8FB),
    onBackground = Color(0xFF101720),
    surface = Color.White,
    onSurface = Color(0xFF101720),
    surfaceVariant = Color(0xFFEDF1F7),
    onSurfaceVariant = Color(0xFF5A6675),
    surfaceTint = BlueDeep,
    surfaceContainerLowest = Color.White,
    surfaceContainerLow = Color(0xFFFBFCFE),
    surfaceContainer = Color(0xFFF3F6FA),
    surfaceContainerHigh = Color(0xFFEDF1F7),
    surfaceContainerHighest = Color(0xFFE4E9F1),
    inverseSurface = Color(0xFF1E252E),
    inverseOnSurface = Color(0xFFF1F4F9),
    inversePrimary = Blue,
    error = Color(0xFFC93030),
    onError = Color.White,
    errorContainer = Color(0xFFFCE1E1),
    onErrorContainer = Color(0xFF6B1010),
    outline = Color(0xFFC3CCD8),
    outlineVariant = Color(0xFFE2E8F0),
    scrim = Color(0xFF000000),
)

/**
 * 字号阶梯。
 *
 * 全部取整：原来散着 7 / 7.5 / 8 / 8.5 / 9 / 9.5 / 10.5 / 11.5 / 12.5 / 13.5 十档半像素字号，
 * 同一层级的文字在不同页面差半号，看起来就是"没对齐"。现在只有下面这些档位：
 *
 *   micro 9（图表刻度，唯一允许小于 10 的地方）· caption 10 · sub 11 · label 12 ·
 *   bodySm 13 · body 14 · titleSm 15 · title 16 · section 17 · headline 20 ·
 *   hero 22 · page 24 · metric 26 · display 30 · 以及锁屏/遮罩里的 34 / 40 / 44 / 46 数字。
 */
object KofType {
    val micro = 9.sp
    val caption = 10.sp
    val sub = 11.sp
    val label = 12.sp
    val bodySm = 13.sp
    val body = 14.sp
    val titleSm = 15.sp
    val title = 16.sp
    val section = 17.sp
    val headline = 20.sp
    val hero = 22.sp
    val page = 24.sp
    val metric = 26.sp
    val display = 30.sp
}

/** 间距阶梯（4dp 网格） */
object KofSpace {
    val xs = 4.dp
    val sm = 8.dp
    val md = 12.dp
    val lg = 16.dp
    val xl = 24.dp
    val xxl = 32.dp

    /** 页面左右留白：360dp 下正文宽 328dp，一行中文约 20 字，读起来不挤 */
    val pageH = 16.dp

    /** 页面上下留白 */
    val pageV = 12.dp

    /** 卡片之间、卡片与小节标题之间的统一间距 */
    val gap = 12.dp
}

/** 圆角阶梯：卡片 18 · 面板/输入 12 · 控件 10 · 勾选框 6 · 胶囊 999 */
object KofRadius {
    val bar = 3.dp
    val check = 6.dp
    val control = 10.dp
    val panel = 12.dp
    val card = 18.dp
    val pill = 999.dp
}

private val KofTypography = Typography(
    displaySmall = TextStyle(fontSize = KofType.display, fontWeight = FontWeight.Bold, lineHeight = 36.sp),
    headlineMedium = TextStyle(fontSize = KofType.page, fontWeight = FontWeight.Bold, lineHeight = 30.sp),
    headlineSmall = TextStyle(fontSize = KofType.hero, fontWeight = FontWeight.Bold, lineHeight = 28.sp),
    titleLarge = TextStyle(fontSize = KofType.section, fontWeight = FontWeight.SemiBold, lineHeight = 24.sp),
    titleMedium = TextStyle(fontSize = KofType.title, fontWeight = FontWeight.SemiBold, lineHeight = 22.sp),
    titleSmall = TextStyle(fontSize = KofType.titleSm, fontWeight = FontWeight.SemiBold, lineHeight = 20.sp),
    bodyLarge = TextStyle(fontSize = KofType.body, lineHeight = 20.sp),
    bodyMedium = TextStyle(fontSize = KofType.bodySm, lineHeight = 19.sp),
    bodySmall = TextStyle(fontSize = KofType.label, lineHeight = 17.sp),
    labelLarge = TextStyle(fontSize = KofType.body, fontWeight = FontWeight.Medium, lineHeight = 18.sp),
    labelMedium = TextStyle(fontSize = KofType.label, fontWeight = FontWeight.Medium, lineHeight = 16.sp),
    labelSmall = TextStyle(fontSize = KofType.sub, fontWeight = FontWeight.Medium, lineHeight = 14.sp),
)

private val KofShapes = Shapes(
    extraSmall = RoundedCornerShape(8.dp),
    small = RoundedCornerShape(KofRadius.panel),
    medium = RoundedCornerShape(14.dp),
    large = RoundedCornerShape(KofRadius.card),
    extraLarge = RoundedCornerShape(20.dp),
)

/** 语义色：colorScheme 里没有"成功 / 警告"这两个角色，单独补一份，明暗各一套 */
@Immutable
data class KofExtraColors(
    val success: Color,
    val onSuccess: Color,
    val warning: Color,
    val onWarning: Color,
)

private val DarkExtra = KofExtraColors(
    success = Color(0xFF3FBF7F),
    onSuccess = Color(0xFF04241A),
    warning = Color(0xFFF5A524),
    onWarning = Color(0xFF2B1B00),
)

private val LightExtra = KofExtraColors(
    success = Color(0xFF17935C),
    onSuccess = Color.White,
    warning = Color(0xFFB46A00),
    onWarning = Color.White,
)

private val LocalKofExtra = staticCompositionLocalOf { DarkExtra }

/** 读语义色：`KofColors.success` / `KofColors.warning` */
object KofColors {
    val success: Color @Composable get() = LocalKofExtra.current.success
    val onSuccess: Color @Composable get() = LocalKofExtra.current.onSuccess
    val warning: Color @Composable get() = LocalKofExtra.current.warning
    val onWarning: Color @Composable get() = LocalKofExtra.current.onWarning
}

/**
 * 锁屏 / 遮罩专用色板。
 *
 * 锁机页永远是深色（全屏盖在别的应用上，半透明白底会透出后面的内容），
 * 所以它不跟系统明暗走，也不读 MaterialTheme：一份固定的语义色板。
 * 原来这个文件里散着 52 处 `Color(0xFF…)`，同一个灰出现五六遍（F2F4F8 ×6、
 * 9AA4B2 ×4、5A6472 ×5…），改一处颜色要全文搜。
 */
object LockPalette {
    /** 整个锁机 Activity 的底色 */
    val bg = Color(0xFF12151B)

    /** 卡片底 */
    val surface = Color(0xFF151A22)
    val surfaceDim = Color(0xFF171B22)
    val surfaceAlt = Color(0xFF1B2029)
    val surfaceHigh = Color(0xFF2A3240)

    /** 前景：正文 / 次正文 / 次要 / 弱 / 禁用 */
    val text = Color(0xFFF2F4F8)
    val textSoft = Color(0xFFE6EAF2)
    val textSecondary = Color(0xFF9AA4B2)
    val textMuted = Color(0xFF7C8798)
    val textDisabled = Color(0xFF5A6472)
    val placeholder = Color(0xFFB9C0CC)

    /** 强调：蓝 / 浅蓝（描边按钮文字） */
    val accent = Color(0xFF7FB4FF)
    val accentSoft = Color(0xFFCFE3FF)

    val gold = Color(0xFFF7C948)
    val sleep = Color(0xFF9C8CFF)
    val strict = Color(0xFFFF8A65)
    val success = Color(0xFF34C759)
    val danger = Color(0xFFE8A9A0)
}

@Composable
fun KofTheme(content: @Composable () -> Unit) {
    val dark = isSystemInDarkTheme()
    CompositionLocalProvider(LocalKofExtra provides if (dark) DarkExtra else LightExtra) {
        MaterialTheme(
            colorScheme = if (dark) Dark else Light,
            typography = KofTypography,
            shapes = KofShapes,
            content = content,
        )
    }
}
