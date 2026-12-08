//! 备份 / 恢复 / 分段重置。
//!
//! 从原来的 `cmds.rs`（2540 行）里拆出来的。命令本身一行没改，
//! 只是让"改遮罩的代码"和"改备份的代码"不再在同一个文件里互相踩。

use super::*;


// ---------------- 备份 ----------------

#[tauri::command]
pub fn backup_make(shared: State<'_, Arc<Shared>>) -> Result<Value, String> {
    crate::backup::make(&shared)
}


#[tauri::command]
pub fn backup_list() -> Value {
    json!(crate::backup::list())
}


/// 恢复备份目录里的某一份。
///
/// `mode`：overwrite（默认，整份换掉）| merge（只补缺的）。
/// 用 Option 而不是必填，是为了让老前端（不传这个参数）照样能调。
#[tauri::command]
pub fn backup_restore(
    shared: State<'_, Arc<Shared>>,
    path: String,
    mode: Option<String>,
    pass: Option<String>,
) -> Result<Value, String> {
    let m = mode.unwrap_or_else(|| "overwrite".into());
    let r = crate::backup::restore_local(&shared, &path, &m, pass.as_deref())?;
    // 恢复完必须重灌运行态：遮罩参数 / 快捷键 / 端口读的都是运行态，
    // 只改 cfg 不重灌，用户会看到"恢复了但好像没生效，重启才好"。
    apply_runtime_cfg(&shared);
    Ok(r)
}


/// 分区重置：只把某一块设置恢复出厂值（重置前自动快照，可撤销）
#[tauri::command]
pub fn config_reset_section(
    shared: State<'_, Arc<Shared>>,
    section: String,
) -> Result<Value, String> {
    let old = shared.config();
    let mut next = old.clone();
    crate::reset::apply(&mut next, &section)?;
    // 纪律闸：重置规则 / 时段 / 睡眠等于削弱当前这一轮自律，必须挡住。
    // 判据和"整份覆盖配置"完全同一套（discipline::config_replace_blocked）。
    if let Some(why) = crate::discipline::config_replace_blocked(&old, &next) {
        return Err(format!("{why}；这段时间不能重置这一块"));
    }
    let snap = crate::reset::save_snapshot(&old, &section)?;
    shared.update_config(|live| crate::reset::apply(live, &section))?;
    apply_runtime_cfg(&shared);
    crate::logs::write(
        "reset",
        &format!("分区重置：{section}（快照 {}）", snap.display()),
    );
    Ok(json!({
        "ok": true,
        "section": section,
        "at": chrono::Local::now().timestamp(),
    }))
}


/// 撤销最近一次分区重置
#[tauri::command]
pub fn config_reset_undo(shared: State<'_, Arc<Shared>>) -> Result<Value, String> {
    let (prev, section, path) = crate::reset::load_latest()?;
    let live = shared.config();
    let mut next = prev;
    // 积分和"另一台设备的统计"不跟着回滚：它们不是"设置"。
    // 把积分回滚到快照，等于撤销这段时间赚到的分。
    next.points = live.points.clone();
    next.settings.peer_stats = live.settings.peer_stats.clone();
    if let Some(why) = crate::discipline::config_replace_blocked(&live, &next) {
        return Err(format!("{why}；现在不能撤销这次重置"));
    }
    {
        let mut w = shared.cfg.write().map_err(|_| "配置锁被占用".to_string())?;
        *w = next.clone();
    }
    cfg::save(&next)?;
    apply_runtime_cfg(&shared);
    crate::reset::drop_snapshot(&path);
    crate::logs::write("reset", &format!("撤销重置：{section}"));
    Ok(json!({ "ok": true, "section": section }))
}


/// 有没有可撤销的重置（设置页那张卡片用）
#[tauri::command]
pub fn config_reset_state() -> Value {
    match crate::reset::latest_snapshot() {
        Some((_, section, at)) => json!({ "has": true, "section": section, "at": at }),
        None => json!({ "has": false }),
    }
}


/// 导出跨设备备份（可选密码，没密码就是明文）
#[tauri::command]
pub async fn backup_export(
    app: AppHandle,
    shared: State<'_, Arc<Shared>>,
) -> Result<Value, String> {
    let name = format!(
        "kof-backup-{}.kofbak",
        chrono::Local::now().format("%Y%m%d-%H%M")
    );
    let picked = app
        .dialog()
        .file()
        .set_title("导出跨设备备份（可拷到手机上恢复）")
        .set_file_name(&name)
        .add_filter("King Of Focus 备份", &["kofbak", "json"])
        .blocking_save_file();
    let path = picked.ok_or_else(|| "已取消导出".to_string())?;
    let mut p = std::path::PathBuf::from(path.to_string());
    if p.extension().is_none() {
        p.set_extension("kofbak");
    }
    crate::backup::export_file(&shared, &p.to_string_lossy())
}


/// 从任意文件导入（手机传过来的也能直接选）
#[tauri::command]
pub async fn backup_import(
    app: AppHandle,
    shared: State<'_, Arc<Shared>>,
    mode: Option<String>,
    pass: Option<String>,
) -> Result<Value, String> {
    let picked = app
        .dialog()
        .file()
        .set_title("选择要恢复的备份文件")
        .add_filter("King Of Focus 备份", &["kofbak", "json"])
        .blocking_pick_file();
    let path = picked.ok_or_else(|| "已取消导入".to_string())?;
    let m = mode.unwrap_or_else(|| "overwrite".into());
    let r = crate::backup::import_file(&shared, &path.to_string(), &m, pass.as_deref())?;
    apply_runtime_cfg(&shared);
    Ok(r)
}


#[tauri::command]
pub fn backup_delete(path: String) -> Result<(), String> {
    crate::backup::delete_file(&path)
}


#[tauri::command]
pub fn backup_open_dir() {
    open_path(crate::backup::dir().to_string_lossy().to_string());
}


#[tauri::command]
pub fn backup_save(
    shared: State<'_, Arc<Shared>>,
    password: String,
    auto_on_start: bool,
) -> Result<(), String> {
    let mut c = shared.config();
    c.settings.backup.password = password;
    c.settings.backup.auto_on_start = auto_on_start;
    cfg::save(&c)?;
    if let Ok(mut w) = shared.cfg.write() {
        *w = c;
    }
    Ok(())
}


#[tauri::command]
pub fn backup_cloud_list(shared: State<'_, Arc<Shared>>) -> Result<Value, String> {
    crate::backup::cloud_list(&shared).map(|v| json!(v))
}


#[tauri::command]
pub fn backup_cloud_upload(shared: State<'_, Arc<Shared>>) -> Result<String, String> {
    crate::backup::cloud_upload(&shared)
}


#[tauri::command]
pub fn backup_cloud_restore(
    shared: State<'_, Arc<Shared>>,
    name: String,
    mode: Option<String>,
    pass: Option<String>,
) -> Result<Value, String> {
    let m = mode.unwrap_or_else(|| "overwrite".into());
    let r = crate::backup::cloud_restore(&shared, &name, &m, pass.as_deref())?;
    apply_runtime_cfg(&shared);
    Ok(r)
}
