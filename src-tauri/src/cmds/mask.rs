//! 专注遮罩（逐像素置顶、跟随时段、媒体暂停）。
//!
//! 从原来的 `cmds.rs`（2540 行）里拆出来的。命令本身一行没改，
//! 只是让"改遮罩的代码"和"改备份的代码"不再在同一个文件里互相踩。

use super::*;


#[tauri::command]
pub fn mask_start(
    app: AppHandle,
    shared: State<'_, Arc<Shared>>,
    pid: u32,
    title: String,
) -> Result<(), String> {
    let hwnd = crate::proc::find_window_by_pid(pid)
        .ok_or_else(|| "找不到该窗口，它可能已经关闭了".to_string())?;
    let m = &*shared.mask;
    m.target.store(hwnd as isize, Ordering::Relaxed);
    m.target_pid.store(pid, Ordering::Relaxed);
    // 手动选中了这个窗口 → 立刻锁定它，不再被"跟随前台"抢走
    m.manual_hwnd.store(hwnd as isize, Ordering::Relaxed);
    m.painted.store(false, Ordering::Relaxed);
    m.on.store(true, Ordering::Relaxed);
    // 选中窗口后立刻上遮罩，不等兜底超时
    crate::mask::wake();

    // 主窗口的层级由用户设置决定，不在这里一刀切成"不置顶"。
    // （以前这里写死 false，用户开了"窗口置顶"也会被这次操作悄悄取消）
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_always_on_top(shared.config().settings.always_on_top);
    }
    let mut c = shared.config();
    c.settings.mask.target_pid = pid;
    c.settings.mask.target_title = title;
    let _ = crate::cfg::save(&c);
    if let Ok(mut w) = shared.cfg.write() {
        *w = c;
    }
    Ok(())
}


#[tauri::command]
pub fn mask_stop(app: AppHandle, shared: State<'_, Arc<Shared>>) {
    shared.mask.on.store(false, Ordering::Relaxed);
    shared.mask.manual_hwnd.store(0, Ordering::Relaxed);
    // 遮罩关了，媒体管控也一起收：把我们停过的媒体还回去
    crate::media::set_active(false);
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_always_on_top(shared.config().settings.always_on_top);
    }

    // 立刻决定 HUD 的去留，不等监控线程下一拍。
    //
    // HUD 在"遮罩开着、又不在自律时段"时出现，唯一作用是「记一笔」。遮罩一关，
    // 这个理由当场消失；可监控线程要等下一拍（默认 0.8 秒，用户把扫描间隔调大
    // 就是好几秒）才收，看起来就是"关不干净"——而 HUD 是置顶窗，多留一秒就一直
    // 压在别的窗口上面。
    //
    // 但**自律生效中不能收**：那时 HUD 是专注状态条（剩余时间/这一节被打断几次）。
    // 所以判定必须和 monitor 里那段完全一致，不能图省事一律 hide。
    let cfg = shared.config();
    let now = crate::sched::now_local();
    let d = crate::discipline::state(&cfg, &now);
    let active = crate::discipline::active_rules(&cfg, &now, &d);
    let session_on =
        !active.is_empty() || crate::discipline::lock_info(&cfg).locked || d.clock_on || d.on_break;
    if !session_on {
        if let Some(w) = app.get_webview_window("hud") {
            let _ = w.hide();
        }
    }
    // 遮罩线程可能正睡在兜底超时里：立刻叫醒它收掉覆盖层
    crate::mask::wake();
}


#[tauri::command]
pub fn mask_set(
    shared: State<'_, Arc<Shared>>,
    opacity: Option<u8>,
    block_click: Option<bool>,
    follow: Option<bool>,
    follow_schedule: Option<bool>,
    media_pause: Option<bool>,
) -> Result<(), String> {
    // 遮罩参数也会写进配置，所以和 save_config 走同一道闸：
    // 以前固化期间拖一下透明度滑块就能改设置并落盘，界面上却写着"改不了设置"。
    deny_if_locked(&shared)?;
    let m = &*shared.mask;
    if let Some(o) = opacity {
        m.opacity.store(o.min(100), Ordering::Relaxed);
    }
    if let Some(v) = follow {
        // 只管"遮罩范围"：跟随当前窗口 / 固定目标。绝不顺手开关遮罩——
        // 开关承载别的含义，正是之前"以为关了其实开着"的根源。
        m.follow.store(v, Ordering::Relaxed);
    }
    if let Some(v) = follow_schedule {
        m.auto_follow.store(v, Ordering::Relaxed);
    }
    if let Some(b) = block_click {
        m.block_click.store(b, Ordering::Relaxed);
    }
    if let Some(v) = media_pause {
        // 媒体管控开关：关掉时立刻把我们停过的媒体还回去
        m.media_pause.store(v, Ordering::Relaxed);
        if !v {
            crate::media::set_active(false);
        }
    }
    // 参数改动也要立刻生效（比如拖不透明度滑块时能实时看到）
    crate::mask::wake();

    // 这几个开关以前只改内存里的原子值，从不写配置：改完界面看着是生效的，
    // 重启后透明度 / 跟随 / 屏蔽点击全部回退，而界面上没有任何"未保存"标记。
    // 与 mask_follow_schedule / mask_media_pause 保持同一口径：改了就落盘。
    let mut c = shared.config();
    let mut dirty = false;
    if let Some(o) = opacity {
        let o = o.min(100);
        if c.settings.mask.opacity != o {
            c.settings.mask.opacity = o;
            dirty = true;
        }
    }
    if let Some(v) = follow {
        if c.settings.mask.follow != v {
            c.settings.mask.follow = v;
            dirty = true;
        }
    }
    if let Some(v) = follow_schedule {
        if c.settings.mask.follow_schedule != v {
            c.settings.mask.follow_schedule = v;
            dirty = true;
        }
    }
    if let Some(b) = block_click {
        if c.settings.mask.block_click != b {
            c.settings.mask.block_click = b;
            dirty = true;
        }
    }
    if let Some(v) = media_pause {
        if c.settings.mask.media_pause != v {
            c.settings.mask.media_pause = v;
            dirty = true;
        }
    }
    if dirty {
        if let Err(e) = cfg::save(&c) {
            crate::mask::mlog(&format!("遮罩设置保存失败：{e}"));
        } else if let Ok(mut w) = shared.cfg.write() {
            *w = c;
        }
    }
    Ok(())
}


/// 设置全局快捷键（带冲突检测：注册失败会回滚到原来的组合）
#[tauri::command]
pub fn mask_hotkey(shared: State<'_, Arc<Shared>>, combo: String) -> Result<(), String> {
    deny_if_locked(&shared)?;
    let m = &*shared.mask;
    let trimmed = combo.trim().to_string();
    let parsed = if trimmed.is_empty() {
        None
    } else {
        match crate::mask::parse_hotkey(&trimmed) {
            Some(v) => Some(v),
            None => return Err("格式不对，需要至少一个修饰键加一个键，例如 Ctrl+Alt+K".into()),
        }
    };

    let (prev_md, prev_vk) = (
        m.hk_mod.load(Ordering::Relaxed),
        m.hk_vk.load(Ordering::Relaxed),
    );
    match parsed {
        Some((md, vk)) => {
            m.hk_mod.store(md, Ordering::Relaxed);
            m.hk_vk.store(vk, Ordering::Relaxed);
        }
        None => m.hk_vk.store(0, Ordering::Relaxed),
    }
    m.hk_gen.fetch_add(1, Ordering::Relaxed);
    std::thread::sleep(std::time::Duration::from_millis(260));
    let ok = m.hk_ok.load(Ordering::Relaxed);

    if !trimmed.is_empty() && !ok {
        // 被别的程序占用 → 回滚，别把用户原来的热键搞丢
        m.hk_mod.store(prev_md, Ordering::Relaxed);
        m.hk_vk.store(prev_vk, Ordering::Relaxed);
        m.hk_gen.fetch_add(1, Ordering::Relaxed);
        return Err(format!("{trimmed} 已被其他程序占用，换一个组合再试"));
    }

    let mut c = shared.config();
    c.settings.mask.hotkey = trimmed.clone();
    c.settings.mask.hotkey_label = trimmed;
    cfg::save(&c)?;
    if let Ok(mut w) = shared.cfg.write() {
        *w = c;
    }
    Ok(())
}


/// 主开关：只改"用户意向"。真正是否生效由遮罩线程算：
/// 生效 = on OR (跟随自律 AND 自律模式生效)，见 mask.rs 注释。
#[tauri::command]
pub fn mask_set_on(shared: State<'_, Arc<Shared>>, on: bool) -> Result<(), String> {
    let m = &*shared.mask;
    let auto_hold = m.auto_follow.load(Ordering::Relaxed) && m.schedule_on.load(Ordering::Relaxed);
    if auto_hold && !on {
        // 自律接管期间不允许手动关：否则遮罩线程下一帧又会按自律状态打开，
        // 界面就会出现"关了又自己开"的鬼畜效果
        return Err("自律模式生效中，遮罩由自律模式接管；等这一段时间结束就会自动恢复".into());
    }
    m.preview_until.store(0, Ordering::Relaxed);
    m.test_lock.store(false, Ordering::Relaxed);
    m.manual_hwnd.store(0, Ordering::Relaxed);
    m.painted.store(false, Ordering::Relaxed);
    m.on.store(on, Ordering::Relaxed);
    // 叫醒遮罩线程：否则它要等到兜底超时（最长 1 秒）才会看到开关变了
    crate::mask::wake();
    Ok(())
}


/// 预览效果：临时打开 5 秒就自动收，不会把主开关改成"已启用"
#[tauri::command]
pub fn mask_preview(shared: State<'_, Arc<Shared>>) -> i64 {
    let m = &*shared.mask;
    let now = chrono::Local::now().timestamp();
    if m.preview_until.load(Ordering::Relaxed) > now {
        // 正在预览 → 再点一次提前结束
        m.preview_until.store(0, Ordering::Relaxed);
        m.test_lock.store(false, Ordering::Relaxed);
        m.on.store(false, Ordering::Relaxed);
        crate::mask::wake();
        return 0;
    }
    m.test_lock.store(true, Ordering::Relaxed);
    m.painted.store(false, Ordering::Relaxed);
    m.on.store(true, Ordering::Relaxed);
    m.preview_until.store(now + 5, Ordering::Relaxed);
    crate::mask::wake();
    5
}


/// 遮罩跟随自律模式
#[tauri::command]
pub fn mask_follow_schedule(shared: State<'_, Arc<Shared>>, enabled: bool) -> Result<(), String> {
    deny_if_locked(&shared)?;
    let m = &*shared.mask;
    m.auto_follow.store(enabled, Ordering::Relaxed);
    crate::mask::wake();    let mut c = shared.config();
    c.settings.mask.follow_schedule = enabled;
    cfg::save(&c)?;
    if let Ok(mut w) = shared.cfg.write() {
        *w = c;
    }
    Ok(())
}


/// 媒体管控开关（遮罩生效时自动暂停被盖住窗口的媒体）
#[tauri::command]
pub fn mask_media_pause(shared: State<'_, Arc<Shared>>, enabled: bool) -> Result<(), String> {
    deny_if_locked(&shared)?;
    let m = &*shared.mask;
    m.media_pause.store(enabled, Ordering::Relaxed);
    if !enabled {
        // 关掉时立刻把我们停过的媒体还回去
        crate::media::set_active(false);
    }
    crate::mask::wake();
    let mut c = shared.config();
    c.settings.mask.media_pause = enabled;
    cfg::save(&c)?;
    if let Ok(mut w) = shared.cfg.write() {
        *w = c;
    }
    Ok(())
}


/// 遮罩自查：返回遮罩线程最后一帧的真实状态，方便判断「没生效」卡在哪一步
#[tauri::command]
pub fn mask_diag() -> String {
    crate::mask::DIAG
        .lock()
        .map(|s| s.clone())
        .unwrap_or_else(|_| "（无数据：遮罩还没启动过）".into())
}


/// 一键测试：立刻以本程序主窗口为目标，用 150ms 动画跑一遍，方便反复调参
#[tauri::command]
pub fn mask_test(app: AppHandle, shared: State<'_, Arc<Shared>>) -> Result<bool, String> {
    mask_test_inner(&app, &shared)
}


/// 供命令行/调试接口复用，UI 与自动化测试走同一条代码路径。
///
/// 语义是「预览」而不是「开启」：固定高亮本程序窗口，5 秒后自动收起，
/// 期间主开关的意向不会被改写——这样界面上永远不会出现
/// "我只是想看下效果，结果遮罩一直开着"的情况。
pub fn mask_test_inner(app: &AppHandle, shared: &Arc<Shared>) -> Result<bool, String> {
    let m = &*shared.mask;
    let now = chrono::Local::now().timestamp();
    if m.preview_until.load(Ordering::Relaxed) > now {
        m.preview_until.store(0, Ordering::Relaxed);
        m.test_lock.store(false, Ordering::Relaxed);
        m.on.store(false, Ordering::Relaxed);
        return Ok(false);
    }

    let self_pid = std::process::id();
    let hwnd = match app.get_webview_window("main") {
        Some(w) => match w.hwnd() {
            Ok(h) => h.0 as isize,
            Err(_) => crate::proc::find_window_by_pid(self_pid).map(|x| x as isize).unwrap_or(0),
        },
        None => return Err("找不到主窗口".into()),
    };
    if hwnd == 0 {
        return Err("找不到主窗口句柄".into());
    }
    // 记住主窗口：跟随前台时若前台是本程序，遮罩要盖的就是这个窗口
    crate::mask::SELF_MAIN.store(hwnd, Ordering::Relaxed);

    m.target.store(hwnd, Ordering::Relaxed);
    m.target_pid.store(self_pid, Ordering::Relaxed);
    m.test_lock.store(true, Ordering::Relaxed);
    m.painted.store(false, Ordering::Relaxed);
    m.on.store(true, Ordering::Relaxed);
    m.preview_until.store(now + 5, Ordering::Relaxed);
    Ok(true)
}
