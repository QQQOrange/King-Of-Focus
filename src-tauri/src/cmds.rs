use crate::cfg;

// 按领域拆开之后，`cmds::get_state` 这类路径不变（下面有一组 glob re-export），
// 所以 `autoopen.rs` 里 `cmds::open_url` 这种真调用一个字都不用改。
//
// 但 `generate_handler![...]` 必须写全路径 `cmds::app::get_state`：
// `#[tauri::command]` 会同时生成一个 `__cmd__<name>` 宏，而宏是
// `pub(crate) use` 进**定义它的那个模块**的，glob re-export 带不出来。
pub mod app;
pub mod backup;
pub mod coach;
pub mod env;
pub mod hud;
pub mod mask;
pub mod net;
pub mod stats;

// Rust 侧真会调的三个（`autoopen` 打开链接、`main` 处理自启与提权）。
// 命令本身在 main.rs 的 generate_handler! 里用全路径注册，不需要再 re-export。
pub use env::{
    apply_autostart, ask_peer_to_elevate, open_path, open_url, test_mode_enter_impl,
    test_mode_exit_impl,
};
// 本地 HTTP 接口（server.rs）会直接调这几个内部实现。
pub use mask::mask_test_inner;

use crate::model::Config;

use crate::shared::Shared;

use serde_json::{json, Value};

use std::os::windows::process::CommandExt;

use std::process::Command;

use std::sync::atomic::Ordering;

use std::sync::Arc;

use tauri::{AppHandle, Manager, State};

use tauri_plugin_dialog::DialogExt;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[link(name = "shell32")]
extern "system" {
    fn ShellExecuteW(
        hwnd: *mut core::ffi::c_void,
        op: *const u16,
        file: *const u16,
        params: *const u16,
        dir: *const u16,
        show: i32,
    ) -> isize;
}


fn wide(s: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}


// `is_admin` 搬去了 `proc.rs`（纯 Win32 查询，mask/diag/server 也要用）。
use crate::proc::is_admin;

/// ShellExecuteW 的失败原因码 → 人话
fn shell_exec_reason(n: usize) -> String {
    match n {
        5 => "你在 UAC 弹窗里点了「否」，或者当前账户没有管理员权限".to_string(),
        2 => "找不到程序文件".to_string(),
        31 => "系统无法启动提权进程".to_string(),
        n => format!("ShellExecute 返回 {n}"),
    }
}


/// 以管理员身份拉起一个新实例（UAC 弹窗由系统负责）。
///
/// `params` 作为命令行参数传给新实例：
///   - `--elevated`          标记"我是提权副本"（跳过本次启动的提权循环）
///   - `--wait-pid=<pid>`    等这个 pid 的进程退出后再接管单实例锁
///
/// 早期版本 params 传的是 NULL，新实例完全不知道自己是谁，
/// 于是被单实例互斥体判定为"重复启动"直接退出 —— 用户看到的就是"点了没反应 / 闪退"。
pub fn spawn_elevated(params: &str) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let op = wide("runas");
    let file = wide(&exe.to_string_lossy());
    let dir = exe
        .parent()
        .map(|p| wide(&p.to_string_lossy()))
        .unwrap_or_else(|| wide(""));
    let ps = wide(params);

    // 返回值 <= 32 就是失败，能区分"用户点了 UAC 的否"和"真的没权限"
    let r = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            file.as_ptr(),
            ps.as_ptr(),
            dir.as_ptr(),
            1, // SW_SHOWNORMAL
        )
    };
    if r as usize <= 32 {
        return Err(format!("提权失败：{}", shell_exec_reason(r as usize)));
    }
    Ok(())
}


/// 提权重启自己：新实例会等本进程退出后再接管单实例锁
pub fn spawn_elevated_self() -> Result<(), String> {
    let params = format!("--elevated --wait-pid={}", std::process::id());
    spawn_elevated(&params)
}


/// 提权失败标记文件：用户拒绝 UAC 后，短时间内不再重复弹窗。
///
/// 名字用 `.elevate_fail` 而不是早期的 `.elevate_try`：
/// 早期版本在"准备提权"时就写标记，导致**提权成功后标记仍在**，
/// 120 秒内的第二次启动会跳过提权 —— 于是"点开先闪退、第 2 次点才正常"，
/// 而且实际运行的实例永远不是管理员。现在只在**提权失败**时才写。
pub const ELEVATE_MARKER: &str = ".elevate_fail";


fn elevate_marker_path() -> std::path::PathBuf {
    crate::cfg::data_dir().join(ELEVATE_MARKER)
}


/// 标记文件是不是"刚失败过"（120 秒内）
pub fn elevate_marker_fresh() -> bool {
    std::fs::metadata(elevate_marker_path())
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .map(|e| e.as_secs() < 120)
        .unwrap_or(false)
}


/// 记下"刚刚提权失败"，避免每次启动都弹 UAC
pub fn mark_elevate_failed() {
    let _ = std::fs::write(elevate_marker_path(), b"1");
}


/// 提权成功后清掉失败标记
pub fn clear_elevate_marker() {
    let _ = std::fs::remove_file(elevate_marker_path());
}


/// 积分解锁的每分钟单价（每天第 n 次解锁 ×1.4 递增）
pub fn unlock_price(cfg: &Config) -> i64 {
    let base = 15f64;
    let mult = 1.4f64.powi(cfg.points.unlock_count_today.min(12) as i32);
    (base * mult).round() as i64
}


/// 固化 / 睡眠锁定期间，凡是会写配置的命令统一从这里拒绝。
///
/// `save_config` 早就这么做了，但「遮罩参数 / 快捷键 / 提醒 / HUD / 分心事件 /
/// 浏览器路径」这些命令各写各的 `cfg::save` —— 锁定期间照样能改、还能落盘，
/// 而界面上的横幅写着"无法修改任何设置"。
pub(crate) fn deny_if_locked(shared: &Shared) -> Result<(), String> {
    if crate::sleep::is_locked(shared) {
        return Err("睡眠时段锁定中：只能用积分解锁，或者等这一段结束".into());
    }
    if crate::discipline::is_locked(shared) {
        let info = crate::discipline::lock_info(&shared.config());
        return Err(format!(
            "自律固化中（{} 结束），现在改不了设置",
            if info.until_text.is_empty() {
                "本时段".to_string()
            } else {
                info.until_text
            }
        ));
    }
    Ok(())
}



/// 把配置灌进运行态（启动时和切换测试模式后都要走这一遍）
pub fn apply_runtime_cfg(shared: &Arc<Shared>) {
    let config = shared.config();
    // 排班/规则变了，"今天的计划时长"跟着变 → 节奏（连续达标）必须重算
    crate::rhythm::invalidate();
    // 浏览器自定义路径要同步给扫描/打开扩展页那一侧
    crate::browsers::set_custom_exe(config.settings.browser_exe.clone());
    sync_custom_browsers(&config);
    let m = &*shared.mask;
    m.opacity.store(config.settings.mask.opacity.min(100), Ordering::Relaxed);
    m.block_click.store(config.settings.mask.block_click, Ordering::Relaxed);
    m.follow.store(config.settings.mask.follow, Ordering::Relaxed);
    if let Some((md, vk)) = crate::mask::parse_hotkey(&config.settings.mask.hotkey) {
        m.hk_mod.store(md, Ordering::Relaxed);
        m.hk_vk.store(vk, Ordering::Relaxed);
        m.hk_gen.fetch_add(1, Ordering::Relaxed);
    }
    m.auto_follow
        .store(config.settings.mask.follow_schedule, Ordering::Relaxed);
    m.target_pid
        .store(config.settings.mask.target_pid, Ordering::Relaxed);
    m.media_pause
        .store(config.settings.mask.media_pause, Ordering::Relaxed);
    // 开关关掉时顺手把停过的媒体还回去（切配置/退出测试模式都会走这里）
    if !config.settings.mask.media_pause {
        crate::media::set_active(false);
    }
}


/// 把配置里的自定义浏览器同步进扫描器（启动与保存两处都要走）
fn sync_custom_browsers(c: &crate::model::Config) {
    let list: Vec<(String, String, String, String)> = c
        .settings
        .custom_browsers
        .iter()
        .map(|b| (b.id.clone(), b.name.clone(), b.exe.clone(), b.ext_page.clone()))
        .collect();
    crate::browsers::set_custom_browsers_all(list);
}


/// 今天累计的"专注"秒数。
///
/// `stats::sample` 把"自律规则生效 / 时段专注 / 固化"记到 `on`，其余记到 `off`；
/// 手动开遮罩现在也算 `on`（用户是主动在专注），所以这里直接求和就是"今天专注了多久"。
/// 只在 HUD 每秒拉一次状态时调用，成本是一个几十项的 map 求和。
fn today_on_secs(shared: &Shared) -> u64 {
    shared
        .stats
        .lock()
        .map(|d| d.on.values().map(|a| a.secs).sum())
        .unwrap_or(0)
}












