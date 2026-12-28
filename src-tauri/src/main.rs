#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod backup;
mod browsers;
mod appname;
mod autoopen;
mod cfg;
mod clock;
mod cmds;
mod diag;
mod discipline;
mod distract;
mod extpage;
mod focus;
mod forcequit;
mod guard;
mod ledger;
mod logs;
mod mask;
mod matcher;
mod media;
mod model;
mod monitor;
mod net;
mod notify;
mod onboard;
mod paths;
mod portable;
mod proc;
mod quotes;
mod report_out;
mod reset;
mod review;
mod rhythm;
mod poster;
mod boot;
mod sched;
mod server;
mod shared;
mod sleep;
mod stats;
mod sweep;
mod testmode;
mod sync;
mod update;
mod updsel;
mod version;
mod winstate;

use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::Manager;

#[link(name = "kernel32")]
extern "system" {
    fn CreateMutexW(attr: *const u8, owner: i32, name: *const u16) -> *mut std::ffi::c_void;
    fn CloseHandle(h: *mut std::ffi::c_void) -> i32;
    fn SetLastError(code: u32);
}

const INSTANCE_MUTEX: &str = "Local\\KingOfFocus-SingleInstance";

/// 当前进程持有的单实例互斥体句柄（故意不随进程关闭，进程退出时由系统回收）
static INSTANCE_LOCK: std::sync::atomic::AtomicPtr<std::ffi::c_void> =
    std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());

/// 尝试创建单实例互斥体，成功返回 true
fn create_instance_lock() -> bool {
    let name: Vec<u16> = format!("{INSTANCE_MUTEX}\0").encode_utf16().collect();
    unsafe {
        // 先清零上次错误码：CreateMutexW 在"已存在"时会设 183，成功时不保证清掉旧值。
        SetLastError(0);
        let h = CreateMutexW(std::ptr::null(), 1, name.as_ptr());
        let err = std::io::Error::last_os_error();
        if h.is_null() {
            return match err.raw_os_error() {
                // 183 = 句柄存在但打不开（已持有）；5 = ACCESS_DENIED，同名互斥体由提权实例持有。
                // 两种情况都说明已经有一个实例在跑 —— 必须拦住重复启动，
                // 不能像以前那样 fail-open（否则提权实例旁边还能再起一个普通实例）。
                Some(183) | Some(5) => {
                    if err.raw_os_error() == Some(5) {
                        logs::write("boot", "单实例锁：已有实例在运行且权限更高（ACCESS_DENIED）");
                    }
                    false
                }
                // 其它失败（极少数受限环境）：宁可放行也别让程序彻底打不开，但必须留痕。
                _ => {
                    logs::write(
                        "boot",
                        &format!("单实例锁创建失败，按放行处理：{err}"),
                    );
                    true
                }
            };
        }
        if err.raw_os_error() == Some(183) {
            // 已存在：必须关掉这个句柄，否则互斥体对象永远不销毁，
            // 提权副本会一直拿到 183，永远接不了班。
            CloseHandle(h);
            return false;
        }
        INSTANCE_LOCK.store(h, Ordering::SeqCst);
        true
    }
}

/// 主动释放单实例锁（提权交接时用，让新实例能立刻接管）
#[allow(dead_code)]
pub fn release_instance_lock() {
    let p = INSTANCE_LOCK.swap(std::ptr::null_mut(), Ordering::SeqCst);
    if !p.is_null() {
        unsafe {
            CloseHandle(p);
        }
    }
}

/// 抢单实例锁。
///
/// `elevated = true` 表示这是提权副本：它是被上一个进程"接班"的，
/// 上一个进程可能还没退干净，所以这里要轮询等待，最多等 15 秒。
/// 早期版本这里直接 return，导致提权副本一启动就被判定为"重复启动"退出 ——
///
/// 也就是用户看到的"点开先闪退、第 2 次点才正常"。
fn acquire_instance(elevated: bool) -> bool {
    if create_instance_lock() {
        return true;
    }
    if !elevated {
        return false;
    }
    for _ in 0..150 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        if create_instance_lock() {
            return true;
        }
    }
    false
}

/// 从命令行参数里解析 `--wait-pid=1234`
fn arg_wait_pid(args: &[String]) -> Option<u32> {
    args.iter()
        .find_map(|a| a.strip_prefix("--wait-pid="))
        .and_then(|v| v.trim().parse::<u32>().ok())
}

/// 等指定的原进程真正退出（提权交接用）
///
/// 必须等它退出、并且互斥体随之释放，提权副本才能干净地接管。
/// 直接抢锁会拿到 ERROR_ALREADY_EXISTS，然后只能干等。
fn wait_process_exit(pid: u32, timeout_ms: u64) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(timeout_ms);
    while std::time::Instant::now() < deadline {
        if !proc::is_alive(pid) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

fn main() {
    // 守护进程模式：由主进程在锁定时拉起，只负责"主进程被杀就复活它"
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--guard") {
        // 守护是从一份改名的副本（kof-guard.exe）跑起来的，
        // 复活时必须知道"主程序在哪"，否则会把守护自己当成主程序拉起来。
        if let Some(i) = args.iter().position(|a| a == "--main-exe") {
            if let Some(p) = args.get(i + 1) {
                guard::set_main_exe(p);
            }
        }
        guard::guard_main();
        return;
    }
    // 提权副本标记：由 spawn_elevated("--elevated") 传入
    let elevated = args.iter().any(|a| a == "--elevated");
    // 被守护拉起来的复活实例：不清"别复活"哨兵，
    // 否则守护下一轮又能把它复活，"强制退出"就白按了。
    let respawned = args.iter().any(|a| a == "--respawn");
    if !respawned {
        crate::guard::clear_quit_sentinel();
    }

    // 提权副本：先等原进程真正退出（它退出会释放单实例互斥体），
    // 再去抢锁 —— 否则会一直拿到 ERROR_ALREADY_EXISTS。
    if elevated {
        if let Some(pid) = arg_wait_pid(&args) {
            wait_process_exit(pid, 20_000);
        }
    }

    // 配置要先读：单实例冲突时得知道"用户要求管理员吗"才能决定下一步。
    // 日志在配置路径确定后立刻开始记：配置本身读坏了正是最需要日志的时候。
    logs::init();
    logs::install_panic_hook();
    // 连续异常启动 → 安全模式。必须在读配置之前判定：
    // 如果是配置本身把程序崩掉的，安全模式要能拦住后面的拦截逻辑。
    let boot_attempts = boot::begin();
    if boot::safe() {
        logs::write(
            "boot",
            &format!("连续第 {boot_attempts} 次异常启动 → 进入安全模式（不拦截、不遮罩）"),
        );
    }
    let config = cfg::load();
    logs::write(
        "boot",
        &format!(
            "启动 v{} · {} · arch={} · 管理员={} · 提权副本={} · 数据目录={}",
            version::VERSION,
            if testmode::on() { "测试模式" } else { "正式" },
            std::env::consts::ARCH,
            crate::proc::is_admin(),
            elevated,
            cfg::data_dir().display()
        ),
    );

    // 先抢单实例锁：已经有实例在跑就安静退出。
    // 顺序很重要 —— 必须先确认"没有别的实例"，再决定要不要弹 UAC，
    // 否则用户重复双击 exe 时会莫名弹一次 UAC。
    if !acquire_instance(elevated) {
        // 例外：设置要求管理员、而我（以及正在跑的那个）都不是管理员时，
        // 请正在运行的那个实例自己提权重启。
        // 不这么做的话，托盘里那个开机以普通权限起来的实例会一直占着锁，
        // 用户每次双击都只是"重复启动被忽略"，永远拿不到管理员。
        if !elevated && config.settings.run_as_admin && !crate::proc::is_admin() {
            match cmds::ask_peer_to_elevate(&config) {
                Ok(msg) => println!("[King Of Focus] {msg}"),
                Err(e) => eprintln!("[King Of Focus] 提权请求失败：{e}"),
            }
        }
        return;
    }

    // 清理早期版本的提权标记（.elevate_try）。
    // 旧版在"准备提权"时就写标记，提权成功后也不删 —— 结果 120 秒内的
    // 第二次启动会跳过提权，实际跑的实例永远不是管理员。
    let _ = std::fs::remove_file(cfg::data_dir().join(".elevate_try"));

    // 提权副本：清掉"上次提权失败"的标记
    if elevated {
        cmds::clear_elevate_marker();
    } else if config.settings.run_as_admin && !crate::proc::is_admin() {
        // 启动即提权。必须发生在创建窗口之前：
        // 否则会先弹出一个普通权限的窗口再被杀掉 —— 用户看到的"闪退"。
        if !cmds::elevate_marker_fresh() {
            match cmds::spawn_elevated_self() {
                Ok(()) => {
                    // 提权副本会等本进程退出（--wait-pid）后再接管单实例锁。
                    // 这里**不要**提前释放锁：提前释放会让"再点一次 exe"的
                    // 第三个进程有机会抢到锁，把提权副本挤掉。
                    // 本进程返回即退出，句柄由系统回收，锁自然释放。
                    return;
                }
                Err(e) => {
                    // UAC 被拒 / 没权限：记录标记 120 秒内不再弹窗，
                    // 但本次仍以普通权限继续跑，不让程序起不来。
                    eprintln!("[king-of-focus] {e}");
                    cmds::mark_elevate_failed();
                }
            }
        }
    }

    // 自启项自愈：升级换过可执行文件名、或刚打开了"以管理员启动"之后，
    // 注册表里那条可能还指着旧路径/旧模式。这里按当前状态重写一次（幂等）。
    let mut autostart_err: Option<String> = None;
    if config.settings.autostart {
        if let Err(e) = cmds::apply_autostart(true, config.settings.run_as_admin) {
            autostart_err = Some(e);
        }
    }

    let shared = Arc::new(shared::Shared::new(config.clone()));
    if let Some(e) = autostart_err {
        shared.say(format!("开机自启设置失败：{e}"));
    }
    // 上次更新装了但没成功（UAC 被拒 / 安装包被拦）：必须说清楚，否则用户以为已是最新
    if update::take_update_failed() {
        shared.say("上次更新没有安装成功（可能取消了 UAC 授权或安装包被拦截），当前仍是旧版本，可以重试");
    }
    if boot::safe() {
        shared.say("连续几次启动都没撑住，已进入安全模式：暂时不拦截、不遮罩。改完规则后点界面顶部的「退出安全模式」即可恢复");
    }
    // 活过 90 秒就算这次启动是好的：清零异常计数、自动退出安全模式。
    // 用后台线程而不是计时器：这里没有异步运行时依赖，越简单越不容易再崩。
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(90));
        boot::mark_ok();
    });
    let shared_exit = shared.clone();

    // 把配置里的遮罩参数灌进运行态
    cmds::apply_runtime_cfg(&shared);

    // 上次是不是被强杀/崩溃过？那种情况下"被别人抬到置顶"的窗口没人还原，
    // 用户的播放器/编辑器会永久挂在最上层。启动时替它们还回去（幂等）。
    mask::heal_stale_raised();

    mask::start(shared.mask.clone());
    stats::start(shared.clone());
    quotes::start(shared.clone());
    // 浏览器/插件状态的后台预热：界面只读内存快照，扫盘永远不占 UI 线程
    browsers::warm_start();

    // 启动时自动备份（只留最近 10 份 / 7 天）
    if config.settings.backup.auto_on_start {
        let sh = shared.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(5));
            // 失败不能吞：磁盘满 / 目录不可写时，用户以为"每天自动备份"一直在跑
            if let Err(e) = backup::make(&sh) {
                sh.say(format!("自动备份失败：{e}"));
            }
        });
    }
    sync::start_auto(shared.clone());
    update::cleanup();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(shared.clone())
        .setup(move |app| {
            // 注：管理员提权已在 main() 里、创建窗口之前完成。
            // 放在 setup() 里会先闪出一个普通权限窗口再被杀掉（用户看到的"闪退"）。
            // 恢复上次的窗口位置/大小（单独存 window.json，不进同步配置）
            if let Some(w) = app.get_webview_window("main") {
                winstate::restore(&w);
            }
            // 运行时再设一次窗口图标，保证任务栏/Alt+Tab 用的是新图标
            for label in ["main", "hud"] {
                if let Some(w) = app.get_webview_window(label) {
                    if let Ok(img) = tauri::image::Image::from_bytes(include_bytes!("../icons/icon.png")) {
                        let _ = w.set_icon(img);
                    }
                }
            }

            let show = MenuItem::with_id(app, "show", "打开主界面", true, None::<&str>)?;
            let mask_item = MenuItem::with_id(app, "mask", "开关专注遮罩", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "退出 King Of Focus", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &mask_item, &quit])?;
            let icon = tauri::image::Image::from_bytes(include_bytes!("../icons/32x32.png"))?;

            let sh_menu = shared.clone();
            TrayIconBuilder::with_id("kof")
                .icon(icon)
                .tooltip("King Of Focus")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(move |app, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                    "mask" => {
                        // 自律接管期间，遮罩的开关由自律状态决定：
                        // 这里再翻一次"用户意向"只会让界面显示和实际不一致。
                        // 和被占用的热键一样，给一句提示说明为什么点了没反应。
                        let m = &*sh_menu.mask;
                        let auto_hold = m.auto_follow.load(Ordering::Relaxed)
                            && m.schedule_on.load(Ordering::Relaxed);
                        if auto_hold {
                            if let Ok(mut n) = m.notice.lock() {
                                *n = Some(
                                    "自律模式生效中，遮罩由自律模式接管；结束时会自动恢复".into(),
                                );
                            }
                        } else {
                            let on = m.on.load(Ordering::Relaxed);
                            m.on.store(!on, Ordering::Relaxed);
                        }
                        // 只更新置顶，不把窗口叫出来：用户很可能正把主窗口收在托盘里
                        // 用菜单切遮罩，弹窗会直接打断专注。
                        if let Some(w) = app.get_webview_window("main") {
                            if w.is_visible().unwrap_or(true) {
                                let _ = w.set_always_on_top(sh_menu.config().settings.always_on_top);
                            }
                        }
                    }
                    "quit" => {
                        match crate::discipline::exit_blocked(&sh_menu.config()) {
                            Some(why) => {
                                // 自律时段内：拦截退出。
                                // 以前这里是"提示 + 把主界面拉到前面"，用户点了退出却
                                // 看到界面自己跳出来——现在只弹一张不抢焦点的提示卡。
                                let body = if crate::notify::is_en(&app) {
                                    format!(
                                        "<b>{}</b><br>A discipline session is running — the app cannot quit before it ends.",
                                        crate::notify::esc(&why)
                                    )
                                } else {
                                    format!(
                                        "<b>{}</b><br>这段时间是自律时段，结束前程序不能退出。",
                                        crate::notify::esc(&why)
                                    )
                                };
                                crate::notify::toast(
                                    &app,
                                    "app",
                                    &crate::notify::tr(&app, "现在不能退出", "Cannot quit right now"),
                                    &body,
                                    &crate::notify::tr(&app, "自律模式", "Discipline"),
                                    5,
                                );
                                sh_menu.say(why);
                            }
                            None => {
                                crate::forcequit::cleanup_for_exit(&sh_menu);
                                app.exit(0);
                            }
                        }
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    // 单击或双击都直接打开主界面
                    let hit = matches!(
                        event,
                        TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }
                            | TrayIconEvent::DoubleClick { button: MouseButton::Left, .. }
                    );
                    if hit {
                        let app = tray.app_handle();
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.unminimize();
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                })
                .build(app)?;

            // 关窗口 = 收进托盘，**不**动遮罩
            if let Some(win) = app.get_webview_window("main") {
                let sh = shared.clone();
                let w2 = win.clone();
                let app_h = win.app_handle().clone();
                win.on_window_event(move |event| {
                    // 窗口几何：拖动/缩放时防抖保存，关闭前再存一次
                    match event {
                        tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_) => {
                            winstate::save_debounced(&w2);
                        }
                        _ => {}
                    }
                    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                        // ---- Alt+F4 识别（关键）----
                        // Alt+F4 和点右上角 X 在 Win32 层面是**同一条路**
                        // （Alt+F4 → WM_SYSCOMMAND(SC_CLOSE) → WM_CLOSE → CloseRequested），
                        // Tauri 报出来的事件完全一样，字段里没有任何东西能区分。
                        // 唯一的区别是：按 Alt+F4 的那一刻用户的手还按在 Alt 上，
                        // 点 X 时 Alt 一定是松开的。
                        //
                        // 所以这里必须单独判：Alt+F4 = 用户的"强制退出"意图，
                        // 哪怕此刻正在自律时段里、哪怕设了"关闭窗口时收进托盘"，
                        // 也要真的把程序停下来 —— 这正是"强制退出"的意义。
                        // 反过来，点 X 仍然走原来的规则（收进托盘 / 时段内拦截）。
                        if crate::forcequit::is_alt_f4_close() {
                            api.prevent_close();
                            // 自律时段内关掉了「允许退出」时，这里会被拒，
                            // 窗口保持原样（上面已经 prevent_close）。
                            let _ = crate::forcequit::force_quit(&app_h, &sh);
                            return;
                        }
                        // 关闭主窗口 ≠ 关掉专注遮罩。
                        //
                        // 这里以前是"顺手把遮罩关掉，避免黑屏下找不到人"，结果是：
                        // 用户点 X 把主窗口收进托盘（进程还在、自律还在继续），
                        // 遮罩跟着消失 —— 专注场景直接失效，而且用户没有任何提示。
                        // 遮罩开关只归"用户意向"和"跟随自律"两条，窗口生命周期不许碰它：
                        // 想关遮罩有全局热键和托盘菜单，不需要靠关窗口来兜底。
                        if sh.config().settings.close_to_tray {
                            api.prevent_close();
                            let _ = w2.hide();
                        } else if let Some(why) = crate::discipline::exit_blocked(&sh.config()) {
                            // 自律时段内：连"关窗口"这条退路也不给。
                            // 窗口保持打开，只弹一张不抢焦点的提示卡说明原因。
                            api.prevent_close();
                            let body = if crate::notify::is_en(&app_h) {
                                format!(
                                    "<b>{}</b><br>A discipline session is running — the app cannot quit before it ends.",
                                    crate::notify::esc(&why)
                                )
                            } else {
                                format!(
                                    "<b>{}</b><br>这段时间是自律时段，结束前程序不能退出。",
                                    crate::notify::esc(&why)
                                )
                            };
                            crate::notify::toast(
                                &app_h,
                                "app",
                                &crate::notify::tr(&app_h, "现在不能退出", "Cannot quit right now"),
                                &body,
                                &crate::notify::tr(&app_h, "自律模式", "Discipline"),
                                5,
                            );
                        }
                    }
                });
            }

            // 启动时应用「窗口置顶」设置（之前这一项根本没被读过）
            if shared.config().settings.always_on_top {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.set_always_on_top(true);
                    crate::mask::raise_self();
                }
            }

            monitor::start(app.handle().clone(), shared.clone());
            crate::sleep::start(app.handle().clone(), shared.clone());
            // 分心事件：段结束汇总 + 未完成项按间隔提醒
            crate::distract::start(app.handle().clone(), shared.clone());
            server::start(app.handle().clone(), shared.clone());

            // 强制退出监听：Ctrl+Alt+F4（任意前台）/ Alt+F4（本程序在前台）
            crate::forcequit::start(app.handle().clone(), shared.clone());

            // 记住主窗口句柄：遮罩允许把洞挖在本程序身上（盖住 King Of Focus 自己）
            if let Some(w) = app.get_webview_window("main") {
                if let Ok(h) = w.hwnd() {
                    mask::SELF_MAIN.store(h.0 as isize, std::sync::atomic::Ordering::Relaxed);
                }
            }
            // 记住 HUD 句柄：它上面有「记一笔」（分心事件），遮罩必须让它浮在最上面
            if let Some(w) = app.get_webview_window("hud") {
                if let Ok(h) = w.hwnd() {
                    mask::HUD_HWND.store(h.0 as isize, std::sync::atomic::Ordering::Relaxed);
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            cmds::app::get_state,
            cmds::app::save_config,
            cmds::app::list_windows,
            cmds::env::pick_path,
            cmds::hud::hud_capture,
        cmds::mask::mask_start,
            cmds::mask::mask_stop,
            cmds::mask::mask_set,
            cmds::mask::mask_hotkey,
            cmds::mask::mask_follow_schedule,
            cmds::mask::mask_media_pause,
            cmds::mask::mask_set_on,
            cmds::mask::mask_preview,
            cmds::mask::mask_test,
            cmds::mask::mask_diag,
            cmds::env::open_path,
            cmds::env::open_config_dir,
            cmds::env::open_extension_dir,
            cmds::env::restart_as_admin,
            cmds::env::set_autostart,
            cmds::env::set_run_as_admin,
            cmds::app::set_always_on_top,
            cmds::env::test_mode_enter,
            cmds::env::test_mode_exit,
            // 下面几条命令是"当前界面没有入口"的（审查报告里点过名）。保留是因为
            // 它们各自有明确用途，且都有更强的替代入口 —— 不是忘了接：
            //   · test_mode_status：与 test_mode_enter/exit 成对，供排查用
            //   · hide_window / show_main：托盘单击已经覆盖，留给未来的快捷方式
            //   · stats_flush：退出流程会自动落盘，需手动催一次时用
            //   · browser_check_path：browser_set_path 会自己校验，留着给外部脚本
            //   · quit_app：设置页已有更强的「立即强制退出」（不受自律拦截）
            cmds::env::test_mode_status,
            cmds::env::browsers_scan,
            cmds::env::browser_open_ext,
            cmds::env::browser_open_folder,
            cmds::env::browser_ext_info,
            cmds::env::browser_set_path,
            cmds::env::browser_check_path,
            cmds::env::browser_custom_save,
            cmds::env::browser_custom_remove,
            cmds::app::quit_app,
            cmds::app::force_quit,
            cmds::app::hide_window,
            cmds::app::show_main,
            cmds::coach::points_unlock,
            cmds::coach::quote_fetch,
            cmds::coach::sleep_state,
            cmds::coach::sleep_unlock,
            cmds::hud::hud_state,
            cmds::hud::hud_set_look,
            cmds::app::hud_save,
            cmds::app::notify_save,
            cmds::backup::backup_make,
            cmds::backup::backup_list,
            cmds::backup::backup_restore,
            cmds::backup::backup_export,
        cmds::app::diag_export,
        cmds::stats::poster_save,
        cmds::env::safe_mode_leave,
        cmds::backup::config_reset_section,
        cmds::backup::config_reset_undo,
        cmds::backup::config_reset_state,
            cmds::backup::backup_import,
            cmds::backup::backup_delete,
            cmds::backup::backup_open_dir,
            cmds::backup::backup_save,
            cmds::backup::backup_cloud_list,
            cmds::backup::backup_cloud_upload,
            cmds::backup::backup_cloud_restore,
            cmds::coach::distract_add,
            cmds::coach::distract_day,
            cmds::coach::distract_month,
            cmds::coach::distract_toggle,
            cmds::coach::distract_delete,
            cmds::coach::distract_clear_done,
            cmds::coach::distract_save,
            cmds::coach::distract_auto_mask,
            cmds::coach::focus_goal_set,
            cmds::coach::focus_goal_state,
            cmds::coach::ledger_today,
            cmds::coach::ledger_range,
            cmds::coach::stake_place,
            cmds::coach::review_week,
            cmds::coach::review_save,
            cmds::coach::onboard_finish,
            cmds::coach::onboard_skip,
            cmds::coach::onboard_try,
            cmds::stats::stats_range,
            cmds::stats::stats_calendar,
        cmds::stats::stats_heatmap,
            cmds::stats::stats_flush,
            cmds::stats::stats_dir_path,
            cmds::stats::report_list,
            cmds::stats::report_get,
            cmds::stats::report_generate,
            cmds::stats::report_delete,
            cmds::stats::report_export,
            cmds::net::sync_save,
            cmds::net::sync_now,
            cmds::net::sync_upload,
            cmds::net::sync_download,
            cmds::net::update_check,
            cmds::net::update_quota,
            cmds::net::update_save,
            cmds::net::update_download,
            cmds::net::update_apply,
            cmds::env::open_url,
        ])
        .build(tauri::generate_context!())
        .expect("King Of Focus 启动失败")
        .run(move |_app, event| {
            if let tauri::RunEvent::Exit = event {
                logs::write("exit", "正常退出（写完统计后进程结束）");
                // 正常退出也算"这次启动是好的"。
                //
                // 不加这一句会有一个很坏的误判：用户开→关→开→关，每次不到 90 秒，
                // 三次之后就满足"连续 3 次异常启动"，程序会莫名进入安全模式
                // （不拦截、不遮罩），而他什么都没做错。
                boot::mark_ok();
                stats::flush(&shared_exit);
            }
        });
}
