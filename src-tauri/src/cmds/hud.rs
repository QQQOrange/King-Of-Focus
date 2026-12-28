//! 悬浮窗（外观、状态、截图）。
//!
//! 从原来的 `cmds.rs`（2540 行）里拆出来的。命令本身一行没改，
//! 只是让"改遮罩的代码"和"改备份的代码"不再在同一个文件里互相踩。

use super::*;


/// HUD 打开/关闭「记一笔」输入框时调用。
///
/// 打开期间遮罩会把 HUD 钉在最上层（每帧），关掉后恢复常规判定。
/// 没有这一步时，用户点开输入框后它会被遮罩盖住——而「记一笔」恰恰是自律时段
/// 里唯一能记录分心事件的入口，盖住它等于这个功能不存在。
#[tauri::command]
pub fn hud_capture(open: bool) {
    crate::mask::hud_capture(open);
}


/// 桌面 HUD 的数据源（1 秒轮询）
/// 设置 HUD 的停靠角与不透明度，并**立刻**生效（不等下一轮轮询）。
///
/// 角用短码（tr/tl/br/bl）；透明度 30–100，越界会被夹住。
/// 落盘之后即使重启也还是用户选的位置和透明度。
#[tauri::command]
pub fn hud_set_look(
    app: AppHandle,
    shared: State<'_, Arc<Shared>>,
    corner: Option<String>,
    opacity: Option<u32>,
    offset_x: Option<i32>,
    offset_y: Option<i32>,
) -> Result<(), String> {
    shared.update_config(|c| {
        if let Some(v) = corner {
            c.settings.hud.corner = v;
        }
        if let Some(v) = opacity {
            c.settings.hud.opacity = v;
        }
        if let Some(v) = offset_x {
            c.settings.hud.offset_x = v.max(0);
        }
        if let Some(v) = offset_y {
            c.settings.hud.offset_y = v.max(0);
        }
        // 归一化（非法角回落 tr，透明度夹到 30–100）
        c.settings.hud.corner = c.settings.hud.corner_norm().to_string();
        c.settings.hud.opacity = c.settings.hud.opacity_pct();
        Ok(())
    })?;
    let cfg = shared.config();
    crate::monitor::place_hud(&app, &cfg);
    Ok(())
}


/// 今天还没处理的分心事件条数（HUD 的「＋」角标）。
fn pending_distract_today() -> u32 {
    let st = crate::distract::load();
    let (_, total, done) = crate::distract::day_of(&st, &crate::distract::today());
    total.saturating_sub(done) as u32
}


/// `hud_state` 里要用的几个标量（从 Value 里挖出来，避免在 json! 里做两遍）
struct FocusBits {
    in_segment: bool,
    goal: String,
    seg_label: String,
    blocks: u32,
}


#[tauri::command]
pub fn hud_state(shared: State<'_, Arc<Shared>>) -> Value {
    let now = chrono::Local::now().timestamp();
    let (on, locked, elapsed, mask_elapsed, remaining, until_text, break_on, break_left, quote, quote_from) = {
        match shared.rt.lock() {
            Ok(rt) => (
                !rt.active.is_empty() || rt.locked,
                rt.locked,
                if rt.since > 0 { (now - rt.since).max(0) } else { 0 },
                if rt.mask_since > 0 { (now - rt.mask_since).max(0) } else { 0 },
                // 距结束：有固化锁就用锁的截止时间；没有固化锁（普通自律）
                // 就用这一阶段还剩多久 —— 以前这里只看 lock_until，
                // 于是"没开固化"的人 HUD 永远显示"本时段没有设定结束时间"，
                // 而 README 明明写着 HUD 会显示距结束时间。
                if rt.lock_until > 0 {
                    (rt.lock_until - now).max(0)
                } else if rt.in_break && rt.break_left > 0 {
                    rt.break_left
                } else if rt.clock_on && rt.clock_left > 0 {
                    rt.clock_left
                } else {
                    0
                },
                rt.lock_until_text.clone(),
                rt.in_break,
                rt.break_left,
                rt.quote.clone(),
                rt.quote_from.clone(),
            ),
            Err(_) => (false, false, 0, 0, 0, String::new(), false, 0, String::new(), String::new()),
        }
    };
    let cfg = shared.config();
    let warn = if !cfg.settings.notify.enabled {
        false
    } else if break_on {
        cfg.settings.notify.break_notify && break_left > 0
            && break_left as i64 <= cfg.settings.notify.break_before.min(120) as i64 * 60
    } else {
        break_left > 0 && break_left as i64 <= cfg.settings.notify.work_before.min(120) as i64 * 60
    };
    let focus = crate::focus::snapshot(&cfg);
    let focus = FocusBits {
        in_segment: focus["inSegment"].as_bool().unwrap_or(false),
        goal: focus["goal"].as_str().unwrap_or("").to_string(),
        seg_label: focus["segLabel"].as_str().unwrap_or("").to_string(),
        blocks: focus["blocks"].as_u64().unwrap_or(0) as u32,
    };
    json!({
        "on": on,
        "locked": locked,
        // 遮罩开着、但不在自律时段里：HUD 这时也会显示（唯一能"记一笔"的入口），
        // 界面要说"遮罩中"而不是"专注中"。
        // 口径必须与 get_state 一致：用户意向 OR 自律接管，而不是只看 on。
        "maskOn": shared.mask.on.load(std::sync::atomic::Ordering::Relaxed)
            || (cfg.settings.mask.follow_schedule
                && shared.mask.schedule_on.load(std::sync::atomic::Ordering::Relaxed)),
        "elapsed": elapsed,
        // 手动遮罩的秒表（没有自律时段时，HUD 用它当计时器）
        "maskElapsed": mask_elapsed,
        // 今天累计的"专注"秒数（自律时段 + 手动遮罩都算进去，见 stats::sample）
        "todaySecs": today_on_secs(&shared),
        "remaining": remaining,
        "untilText": until_text,
        "breakOn": break_on,
        "breakLeft": break_left,
        "warn": warn,
        "quote": quote,
        "quoteFrom": quote_from,
        "theme": cfg.settings.theme,
        // 安全模式：连续几次启动没撑住时会打开，界面顶部要挂一条提示
        "safeMode": crate::boot::safe(),
        // HUD 的语言跟着主界面走（它是个独立窗口，只能自己读）
        "lang": cfg.settings.lang,
        "hudEnabled": cfg.settings.hud.enabled,
        // HUD 自己的外观：页面按这个透明度自己调，改完立刻能看到
        "opacity": cfg.settings.hud.opacity_pct(),
        "corner": cfg.settings.hud.corner_norm(),
        // 「记一笔」按钮：关掉模块就整个不出现（HUD 每秒拉一次，不在这里读盘）
        // 段目标与打断计数：HUD 用它替换掉"语录"那一行（专注时目标比格言有用）
        "inSegment": focus.in_segment,
        "goal": focus.goal,
        "segLabel": focus.seg_label,
        "blocks": focus.blocks,
        "distractOn": cfg.settings.distract.enabled,
        "distractCorner": cfg.settings.distract.button_corner,
        // 今天"还没处理"的分心事件条数。
        //
        // 以前 HUD 只在"刚记完那一下"更新这个数字：在分心事件页把条目勾掉之后，
        // HUD 还显示 3；重启又变空白。两边必须是同一个数。
        "pendingDistract": pending_distract_today(),
    })
}
