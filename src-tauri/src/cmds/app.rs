//! 状态 / 配置 / 窗口 / 退出 / 通知 —— 前端最常用的那一批。
//!
//! 从原来的 `cmds.rs`（2540 行）里拆出来的。命令本身一行没改，
//! 只是让"改遮罩的代码"和"改备份的代码"不再在同一个文件里互相踩。

use super::*;


#[tauri::command]
pub fn get_state(shared: State<'_, Arc<Shared>>, since: Option<u64>) -> Value {
    // 跨天重置解锁次数
    let today = crate::sched::now_local().format("%Y-%m-%d").to_string();
    {
        // 先读一次判断要不要动锁：这个函数每秒被拉一次，
        // 没必要每秒都抢一次写锁。
        let c = shared.config();
        if c.points.day != today {
            // 拿到锁后再确认一次（双检）：这期间别的线程可能已经重置过了。
            let _ = shared.update_config(|c| {
                if c.points.day != today {
                    c.points.day = today.clone();
                    c.points.unlock_count_today = 0;
                }
                Ok(())
            });
        }
    }
    let config = shared.config();
    // 增量状态：界面每 1.5 秒拉一次，而配置（规则 / 语录 / 排班）几分钟才变一次。
    // 每次都把整份配置塞进 IPC，等于每秒序列化 + 传输 + 解析十几 KB 的无用数据。
    //
    // 这里算一个**内容指纹**（序列化一次再做哈希，几十微秒），和前端带来的 `since`
    // 比对：一样就把 config 置 null，前端保留上一份。
    // 用内容哈希而不是"写配置时 +1"的版本号：全项目三十多处直接写 cfg，
    // 逐处加计数一定会漏，漏了就是界面停在旧配置上——那种 bug 极难查。
    // 必须在跨天重置之后算，否则指纹和真正发出去的那份配置对不上。
    let cfg_val = serde_json::to_value(&config).unwrap_or(Value::Null);
    let cfg_rev = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        cfg_val.to_string().hash(&mut h);
        // **必须砍到 53 位**：这个值要经过 JSON → JavaScript，而 JS 的 Number
        // 只有 53 位整数精度。完整的 u64 哈希会在大数上被四舍五入，
        // 前端回传的 since 和这里算出来的永远对不上 —— 功能不报错，但悄悄失效，
        // 表现就是"增量优化写了等于没写"。2^53-1 之内的整数在两端完全一致。
        h.finish() & 0x1F_FFFF_FFFF_FFFF
    };
    let cfg_same = since == Some(cfg_rev);
    let now = crate::sched::now_local();
    // 下面这几项会读盘（intents.json / stakes.json / 统计缓存）。
    // 必须在拿 rt 锁**之前**算完：get_state 每秒被界面拉一次，
    // 而监控线程每一拍都要拿同一把 rt 锁去做拦截判定 ——
    // 把磁盘 IO 放在锁里，遇到慢盘就会把拦截主循环卡住。
    let brief = crate::focus::today_brief(&shared);
    let stake = crate::focus::stake_snapshot(&config);
    let clock_summary = crate::clock::summary(&config);
    let sleep_json = crate::sleep::snapshot(&shared).to_json(&config);
    let sleep_text = crate::sleep::summary(&shared);
    // 连续达标 / 本周对比（只读聚合，自带 60 秒缓存；不要放进下面的 rt 锁里）
    let rhythm = crate::rhythm::get(&shared);
    let (runtime, notice) = {
        // 锁中毒（有人在持锁时 panic 过）不能让整个状态查询跟着崩：
        // 这就是 get_state 的主路径，它一 panic，界面每 1.5 秒崩一次。
        let mut rt = shared.rt.lock().unwrap_or_else(|e| e.into_inner());
        let celebrate = rt
            .celebrate
            .take()
            .map(|(secs, names, blocks)| json!({"secs": secs, "rules": names, "blocks": blocks}));
        // 提示只弹一次：取走即清空
        let m = shared
            .mask
            .notice
            .lock()
            .ok()
            .and_then(|mut g| g.take());
        let app_notice = shared.notice.lock().ok().and_then(|mut g| g.take());
        (
            json!({
                "active": rt.active.iter().map(|(n, m)| json!({"name": n, "mode": m})).collect::<Vec<_>>(),
                "disciplineOn": !rt.active.is_empty() || rt.locked || rt.clock_on,
                "blockedApps": rt.blocked_apps,
                "blockedSites": rt.blocked_sites,
                "nextChange": rt.next_change,
                "events": rt.events,
                "hb": rt.hb_ts,
                "hbBrowser": rt.hb_browser,
                "siteUrl": rt.site_url,
                "siteTitle": rt.site_title,
                // 总览顶部那一块：现在/下一段/今日进度/目标/打断
                "brief": brief,
                // 这一段的质押状态（界面决定显示"押 10 分"还是"已押"）
                "stake": stake,
                "wakeNote": rt.wake_note,
                "wakeAt": rt.wake_at,
                "locked": rt.locked,
                "lockUntil": rt.lock_until,
                "lockUntilText": rt.lock_until_text,
                "lockNames": rt.lock_names,
                "breakOn": rt.in_break,
                "breakAny": rt.on_break,
                "breakLeft": rt.break_left,
                "clockInWindow": rt.clock_in_window,
                "clockWeekday": rt.clock_weekday,
                "clockBreak": rt.clock_break,
                "clockOn": rt.clock_on,
                "clockHour": rt.clock_hour,
                "clockLeft": rt.clock_left,
                "clockSummary": clock_summary,
                "sleep": sleep_json,
                "sleepText": sleep_text,
                "rhythm": rhythm,
                // Hub 顶部那块激励语录要显示"这条是哪来的"，所以连同出处一起给
                "quote": rt.quote.clone(),
                "quoteFrom": rt.quote_from.clone(),
                "notice": app_notice,
                "celebrate": celebrate,
            }),
            m,
        )
    };
    let mask = &*shared.mask;
    let preview_left = {
        let until = mask.preview_until.load(Ordering::Relaxed);
        (until - chrono::Local::now().timestamp()).max(0)
    };
    let user_on = mask.on.load(Ordering::Relaxed);
    let schedule_on = mask.schedule_on.load(Ordering::Relaxed);
    let auto_on = config.settings.mask.follow_schedule && schedule_on;
    json!({
        // 配置没变就发 null：前端保留上一份（见 pull()）
        "config": if cfg_same { Value::Null } else { cfg_val },
        "cfgRev": cfg_rev,
        "runtime": runtime,
        "mask": {
            // on = 最终生效（用户意向 OR 自律接管）；userOn = 用户意向；autoOn = 自律接管
            "on": user_on || auto_on,
            "userOn": user_on,
            "autoOn": auto_on,
            "scheduleOn": schedule_on,
            "painted": mask.painted.load(Ordering::Relaxed),
            "targetPid": mask.target_pid.load(Ordering::Relaxed),
            "opacity": mask.opacity.load(Ordering::Relaxed),
            "blockClick": mask.block_click.load(Ordering::Relaxed),
            "follow": mask.follow.load(Ordering::Relaxed),
            "mediaPause": config.settings.mask.media_pause,
            "hotkey": config.settings.mask.hotkey,
            "hotkeyOk": mask.hk_ok.load(Ordering::Relaxed),
            "followSchedule": config.settings.mask.follow_schedule,
            "previewLeft": preview_left,
            "notice": notice,
        },
        "admin": is_admin(),
        "testMode": crate::testmode::on(),
        "dataDir": cfg::data_dir().to_string_lossy(),
        "browsers": crate::browsers::snapshot(),
        "browserGuard": config.settings.browser_guard,
        "extFolder": crate::browsers::ext_dir().map(|p| p.to_string_lossy().to_string()),
        "extInfo": ext_info_json(),
        "pid": std::process::id(),
        "points": {
            "balance": config.points.balance,
            "earned": config.points.total_earned,
            "unlockUntil": config.points.unlock_until,
            "count": config.points.unlock_count_today,
            "price": unlock_price(&config),
        },
        "version": crate::version::VERSION,
        "buildDate": crate::version::BUILD_DATE,
        // 更新通道的身份：界面照着它显示"我只收哪个平台的包"，也是错配排查的第一条线索
        "platform": crate::updsel::platform_id(),
        "platformLabel": crate::updsel::platform_label(crate::updsel::platform_id()),
        "developer": crate::version::DEVELOPER,
        "repoUrl": crate::version::REPO_URL,
        "tokenDocUrl": crate::version::TOKEN_DOC_URL,
        "appName": crate::version::APP_NAME,
        // 只告诉前端"有没有设置"，任何片段都不外发——令牌不该出现在界面上
        "hasToken": !config.settings.update.token.trim().is_empty(),
        "configPath": cfg::config_path().to_string_lossy(),
        "dataPath": cfg::data_dir().to_string_lossy(),
        "now": now.format("%Y-%m-%d %H:%M").to_string(),
        "weekday": now.format("%u").to_string(),
    })
}


#[tauri::command]
pub fn save_config(shared: State<'_, Arc<Shared>>, config: Config) -> Result<(), String> {
    // 睡眠时段锁定中：所有设置都改不了（这才是"限制所有功能"）。
    // 唯一的出路是锁屏窗口上的「积分解锁」，或者等这一轮睡眠时段结束。
    if crate::sleep::is_locked(&shared) {
        return Err("睡眠时段锁定中：只能用积分解锁，或者等这一段结束".into());
    }
    if crate::discipline::is_locked(&shared) {
        let info = crate::discipline::lock_info(&shared.config());
        return Err(format!(
            "自律固化中（{} 结束），现在改不了设置",
            if info.until_text.is_empty() { "本时段".to_string() } else { info.until_text }
        ));
    }
    // 关键：前端发来的是**上一次 pull 的整份快照**，不是"这次改了哪几个字段"。
    //
    // 以前直接把它落盘，于是快照与实时状态之间的那 0–1.5 秒里，后台加的分、
    // 扣的分、买的解锁时间、写回的同步状态，全部被"退回"到快照值——
    // 而且磁盘也一起退回，重启救不回来。所以服务器自己维护的字段一律以
    // 内存现值（拿到写锁之后的那一份）为准，只有用户能编辑的才采用前端值。
    //
    // 自律时段内还要拒绝"削弱纪律"的改动（关规则、关自律时段、取消已选时段……）：
    // 界面上的开关虽然已经置灰，但真正把关的是这一层，直接调命令也绕不过去。
    shared.update_config(move |live| {
        let mut c = config;
        // —— 服务器自己维护、前端无权修改的字段 ——
        c.points = live.points.clone();
        c.settings.peer_stats = live.settings.peer_stats.clone();
        c.settings.sync.last_sync = live.settings.sync.last_sync;
        c.settings.sync.last_error = live.settings.sync.last_error.clone();
        c.settings.sync.last_result = live.settings.sync.last_result.clone();
        cfg::sanitize(&mut c);
        if let Some(why) = crate::discipline::discipline_violation(live, &c) {
            return Err(why);
        }
        *live = c;
        Ok(())
    })?;
    Ok(())
}


/// 只露头尾的掩码，用于界面展示
fn ext_info_json() -> Value {
    let loc = crate::browsers::ext_location();
    json!({
        "path": loc.path,
        "exists": loc.exists,
        "crx": loc.crx,
        "exeDir": loc.exe_dir,
        "source": loc.source,
    })
}


/// 当前所有有可见窗口的程序（给"选择目标窗口 / 添加应用"用）
/// 和 browsers_scan 同理：枚举窗口 + 读进程名是阻塞操作，不能放在 UI 线程上
#[tauri::command]
pub async fn list_windows() -> Vec<Value> {
    tauri::async_runtime::spawn_blocking(|| {
        let mut seen = std::collections::HashSet::new();
        crate::proc::screen_apps()
            .into_iter()
            .filter(|a| seen.insert(a.pid))
            .map(|a| {
                json!({
                    "pid": a.pid,
                    "name": a.name,
                    "title": a.title,
                    "path": a.path,
                })
            })
            .collect::<Vec<_>>()
    })
    .await
    .unwrap_or_default()
}


#[tauri::command]
pub fn quit_app(app: AppHandle, shared: State<'_, Arc<Shared>>) -> Result<(), String> {
    // 自律时段内不能退出：拦截并给出原因，不跳转到主页面
    if let Some(why) = crate::discipline::exit_blocked(&shared.config()) {
        return Err(why);
    }
    // 走完整的收尾：只 stop_guard 的话，遮罩抬到最上层的窗口不会被还原
    crate::forcequit::cleanup_for_exit(&shared);
    app.exit(0);
    Ok(())
}


/// 强制退出（与 Ctrl+Alt+F4 走同一条路径）
///
/// 与 `quit_app` 的区别：**不受自律时段/专注段的退出拦截**，
/// 也一定走完整的资源清理（守护进程、媒体、遮罩、统计、互斥体）。
#[tauri::command]
pub fn force_quit(app: AppHandle, shared: State<'_, Arc<Shared>>) -> Result<(), String> {
    // 拒绝时把原因带回前端，设置页能直接弹出来，而不是"点了没反应"
    if crate::forcequit::force_quit(&app, &shared) {
        Ok(())
    } else {
        Err(crate::guard::session_quit_hint(&shared.config())
            .unwrap_or_else(|| "现在不能退出".to_string()))
    }
}


/// 主窗口置顶开关。
///
/// 为什么需要它：程序里多处会 `set_always_on_top(false)`（遮罩接管、选中目标窗口、
/// 托盘操作…），而从来没有一处把它设回 true。于是用户感觉"主界面永远在别的窗口
/// 下面，必须先挪开别的窗口才看得见"。这里给一个显式开关，并让那些地方统一读这个值。
#[tauri::command]
pub fn set_always_on_top(
    app: AppHandle,
    shared: State<'_, Arc<Shared>>,
    enabled: bool,
) -> Result<(), String> {
    let mut c = shared.config();
    c.settings.always_on_top = enabled;
    crate::cfg::save(&c)?;
    if let Ok(mut w) = shared.cfg.write() {
        *w = c;
    }
    if let Some(w) = app.get_webview_window("main") {
        w.set_always_on_top(enabled).map_err(|e| e.to_string())?;
        // 从"不置顶"切到"置顶"时，仅设属性不会自己浮上来，得主动抬一次
        if enabled {
            let _ = w.show();
            let _ = w.set_focus();
            crate::mask::raise_self();
        }
    }
    Ok(())
}


#[tauri::command]
pub fn show_main(app: AppHandle) {    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}


#[tauri::command]
pub fn notify_save(
    shared: State<'_, Arc<Shared>>,
    enabled: bool,
    work_before: u32,
    break_before: u32,
    break_notify: bool,
) -> Result<(), String> {
    deny_if_locked(&shared)?;
    let mut c = shared.config();
    c.settings.notify.enabled = enabled;
    c.settings.notify.work_before = work_before.min(120);
    c.settings.notify.break_before = break_before.min(120);
    c.settings.notify.break_notify = break_notify;
    cfg::save(&c)?;
    if let Ok(mut w) = shared.cfg.write() {
        *w = c;
    }
    Ok(())
}


#[tauri::command]
pub fn hud_save(shared: State<'_, Arc<Shared>>, enabled: bool, quote_minutes: u32) -> Result<(), String> {
    deny_if_locked(&shared)?;
    let mut c = shared.config();
    c.settings.hud.enabled = enabled;
    c.settings.hud.quote_minutes = quote_minutes.clamp(5, 1440);
    cfg::save(&c)?;
    if let Ok(mut w) = shared.cfg.write() {
        *w = c;
    }
    Ok(())
}


#[tauri::command]
pub fn hide_window(app: AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
    }
}


#[tauri::command]
pub async fn diag_export(app: AppHandle, shared: State<'_, Arc<Shared>>) -> Result<String, String> {
    let shared = shared.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let name = format!(
            "kof-diag-{}.txt",
            chrono::Local::now().format("%Y%m%d-%H%M")
        );
        let picked = app
            .dialog()
            .file()
            .set_title("导出诊断信息（排查问题时发给我）")
            .set_file_name(&name)
            .add_filter("文本文件", &["txt"])
            .blocking_save_file();
        let path = picked.ok_or_else(|| "已取消导出".to_string())?;
        let mut p = std::path::PathBuf::from(path.to_string());
        if p.extension().is_none() {
            p.set_extension("txt");
        }
        let body = crate::diag::report(&shared);
        std::fs::write(&p, body).map_err(|e| format!("写入失败：{e}"))?;
        crate::logs::write("diag", &format!("导出诊断信息 → {}", p.display()));
        Ok(p.to_string_lossy().to_string())
    })
    .await
    .map_err(|_| "导出线程异常退出".to_string())?
}
