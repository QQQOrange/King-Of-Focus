//! 运行环境：测试模式、浏览器、开机自启、提权、打开目录与链接。
//!
//! 从原来的 `cmds.rs`（2540 行）里拆出来的。命令本身一行没改，
//! 只是让"改遮罩的代码"和"改备份的代码"不再在同一个文件里互相踩。

use super::*;


#[tauri::command]
pub async fn pick_path(app: AppHandle, kind: String) -> Option<String> {
    if kind == "dir" {
        app.dialog()
            .file()
            .set_title("选择文件夹（该文件夹下所有程序都会被拦截）")
            .blocking_pick_folder()
            .map(|p| p.to_string())
    } else {
        app.dialog()
            .file()
            .set_title("选择程序")
            .add_filter("程序", &["exe", "lnk"])
            .blocking_pick_file()
            .map(|p| p.to_string())
    }
}


/// 进入测试模式：换到独立数据目录，所有功能照常生效，但自律模式可以随时开关
#[tauri::command]
pub fn test_mode_enter(shared: State<'_, Arc<Shared>>) -> Result<Value, String> {
    test_mode_enter_impl(&shared)
}


pub fn test_mode_enter_impl(shared: &Arc<Shared>) -> Result<Value, String> {
    if crate::testmode::on() {
        return Ok(json!({"on": true}));
    }
    // 进入测试模式会切到独立的数据目录，等于把正式环境的规则整份"换掉"，
    // 而 testmode::on() 还会让固化锁定与纪律校验全部短路。
    // 所以它是比"关规则"更彻底的逃逸口，必须和退出程序一样挡住。
    //
    // 判据不能用 exit_blocked：它默认放行（「自律时段内允许退出」是开着的），
    // 于是休息段、或者任何非固化时段都能溜进测试模式，进去之后再关规则就没人管了。
    // README 写的是"整个自律时段内都不能进"。
    if crate::discipline::state(&shared.config(), &crate::sched::now_local()).clock_in {
        return Err("自律时段生效中，不能进入测试模式".into());
    }
    // 先把正式数据落盘，避免切换时丢当前累计
    crate::stats::flush(shared);
    crate::testmode::enter()?;
    let c = cfg::load();
    if let Ok(mut w) = shared.cfg.write() {
        *w = c;
    }
    crate::stats::reload_today(shared);
    apply_runtime_cfg(shared);
    Ok(json!({
        "on": true,
        "dataDir": cfg::data_dir().to_string_lossy(),
        "configPath": cfg::config_path().to_string_lossy(),
    }))
}


/// 退出测试模式。keep=true 保留测试期间的设置与数据（合并进正式环境），false 全部丢弃。
#[tauri::command]
pub fn test_mode_exit(shared: State<'_, Arc<Shared>>, keep: bool) -> Result<Value, String> {
    test_mode_exit_impl(&shared, keep)
}


pub fn test_mode_exit_impl(shared: &Arc<Shared>, keep: bool) -> Result<Value, String> {
    if !crate::testmode::on() {
        return Ok(json!({"on": false}));
    }
    // keep=true 会把测试期间改过的配置整份盖回正式环境 —— 那是"换配置"，
    // 自律时段里必须拒绝（进得来、出得去，但不能把改松的配置带出去）。
    if keep && crate::discipline::state(&shared.config(), &crate::sched::now_local()).clock_in {
        return Err("自律时段生效中，不能把测试配置合并回正式配置；请先退出并丢弃".into());
    }
    crate::stats::flush(shared);
    crate::testmode::exit(keep)?;
    let c = cfg::load();
    if let Ok(mut w) = shared.cfg.write() {
        *w = c;
    }
    crate::stats::reload_today(shared);
    apply_runtime_cfg(shared);
    Ok(json!({
        "on": false,
        "kept": keep,
        "dataDir": cfg::data_dir().to_string_lossy(),
    }))
}


#[tauri::command]
pub fn test_mode_status() -> Value {
    json!({
        "on": crate::testmode::on(),
        "dataDir": cfg::data_dir().to_string_lossy(),
        "prodDir": cfg::prod_data_dir().to_string_lossy(),
    })
}



/// 重新探测已安装的浏览器与插件状态（用户点「重新检测」/ 启动时调用）
///
/// async + spawn_blocking：这条命令要枚举窗口、读各浏览器的 Preferences，
/// 全是阻塞 IO/系统调用。同步命令跑在 UI 线程上，一旦某个窗口无响应就会把界面顶死。
#[tauri::command]
pub async fn browsers_scan() -> Value {
    tauri::async_runtime::spawn_blocking(|| {
        let list = crate::browsers::scan(true);
        let installed = list.iter().filter(|b| b.installed).count();
        let broken = list
            .iter()
            .filter(|b| b.installed && (b.ext == "notInstalled" || b.ext == "disabled"))
            .count();
        json!({
            "list": list,
            "installed": installed,
            "broken": broken,
            "extFolder": crate::browsers::ext_dir().map(|p| p.to_string_lossy().to_string()),
        })
    })
    .await
    .unwrap_or_else(|e| json!({"list": [], "error": format!("扫描失败：{e}")}))
}


/// 打开某个浏览器的扩展管理页（安装流程第一步），并给 10 分钟保护期
///
/// 一定要 async：同步命令是在 **UI 线程**上执行的，而 `CreateProcessW` 在
/// "Edge/Chrome 是 AppX 执行别名 / 杀软正在扫描 / 已有实例要交接"这几种情况下
/// 会阻塞几百毫秒到几十秒。那一整段时间 WebView 的消息循环停摆，
/// 表现出来的就是"点安装插件 → 整个界面卡死"。
/// 改成 async 之后它跑在异步运行时的阻塞线程池里，界面永远能继续响应。
#[tauri::command]
pub async fn browser_open_ext(key: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || crate::browsers::open_ext_page(&key))
        .await
        .map_err(|e| format!("启动进程失败：{e}"))?
}


/// 设置/清除某个浏览器的自定义主程序路径。
///
/// `path` 为空 = 清除该浏览器的自定义设置（回退到自动检测）。
/// 非空时必须通过校验（存在、是文件、是 .exe），否则直接报错、不写入配置——
/// 存一个坏路径进去比不存更糟，用户会以为已经设好了。
#[tauri::command]
pub fn browser_set_path(
    shared: State<'_, Arc<Shared>>,
    key: String,
    path: String,
) -> Result<String, String> {
    let trimmed = path.trim().trim_matches('"').to_string();
    let mut c = shared.config();

    if trimmed.is_empty() {
        c.settings.browser_exe.remove(&key);
        cfg::save(&c)?;
        if let Ok(mut w) = shared.cfg.write() {
            *w = c.clone();
        }
        crate::browsers::set_custom_exe(c.settings.browser_exe.clone());
        sync_custom_browsers(&c);
        return Ok("已清除自定义路径，改为自动检测".into());
    }

    let p = crate::browsers::validate_exe(&trimmed)?;
    let normalized = p.to_string_lossy().to_string();
    c.settings.browser_exe.insert(key.clone(), normalized.clone());
    cfg::save(&c)?;
    if let Ok(mut w) = shared.cfg.write() {
        *w = c.clone();
    }
    crate::browsers::set_custom_exe(c.settings.browser_exe.clone());
    sync_custom_browsers(&c);
    Ok(format!("已保存：{normalized}"))
}


/// 新增或修改一个自定义浏览器（exe 必须存在，避免登记一个点不开的路径）。
#[tauri::command]
pub fn browser_custom_save(
    shared: State<'_, Arc<Shared>>,
    id: String,
    name: String,
    exe: String,
    ext_page: String,
) -> Result<Value, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("请给这个浏览器起个名字".into());
    }
    let p = crate::browsers::validate_exe(&exe)?;
    let normalized = p.to_string_lossy().to_string();

    let mut c = shared.config();
    let cid = if id.trim().is_empty() {
        format!("c{}", chrono::Local::now().timestamp_millis())
    } else {
        id.trim().to_string()
    };
    let page = ext_page.trim().to_string();
    if let Some(b) = c.settings.custom_browsers.iter_mut().find(|b| b.id == cid) {
        b.name = name.clone();
        b.exe = normalized.clone();
        b.ext_page = page.clone();
    } else {
        if c.settings.custom_browsers.len() >= 16 {
            return Err("最多登记 16 个自定义浏览器".into());
        }
        c.settings.custom_browsers.push(crate::model::CustomBrowser {
            id: cid.clone(),
            name: name.clone(),
            exe: normalized.clone(),
            ext_page: page,
        });
    }
    crate::cfg::sanitize(&mut c);
    cfg::save(&c)?;
    if let Ok(mut w) = shared.cfg.write() {
        *w = c.clone();
    }
    let list: Vec<(String, String, String, String)> = c
        .settings
        .custom_browsers
        .iter()
        .map(|b| (b.id.clone(), b.name.clone(), b.exe.clone(), b.ext_page.clone()))
        .collect();
    crate::browsers::set_custom_browsers_all(list);
    Ok(json!({"ok": true, "id": cid, "name": name, "exe": normalized}))
}


/// 删掉一个自定义浏览器
#[tauri::command]
pub fn browser_custom_remove(shared: State<'_, Arc<Shared>>, id: String) -> Result<Value, String> {
    let mut c = shared.config();
    let before = c.settings.custom_browsers.len();
    c.settings.custom_browsers.retain(|b| b.id != id);
    if c.settings.custom_browsers.len() == before {
        return Err("没找到这条记录".into());
    }
    cfg::save(&c)?;
    if let Ok(mut w) = shared.cfg.write() {
        *w = c.clone();
    }
    let list: Vec<(String, String, String, String)> = c
        .settings
        .custom_browsers
        .iter()
        .map(|b| (b.id.clone(), b.name.clone(), b.exe.clone(), b.ext_page.clone()))
        .collect();
    crate::browsers::set_custom_browsers_all(list);
    Ok(json!({"ok": true}))
}


/// 校验一个路径但不保存（供界面在选完文件后即时提示）
#[tauri::command]
pub fn browser_check_path(path: String) -> Result<String, String> {
    crate::browsers::validate_exe(&path).map(|p| p.to_string_lossy().to_string())
}


/// 扩展目录信息（路径 / 是否存在 / CRX / 程序目录 / 来源），供安装引导展示与复制
#[tauri::command]
pub fn browser_ext_info() -> Value {
    let loc = crate::browsers::ext_location();
    json!({
        "path": loc.path,
        "exists": loc.exists,
        "crx": loc.crx,
        "exeDir": loc.exe_dir,
        "source": loc.source,
    })
}


/// 在资源管理器里打开 extension 目录（"加载已解压的扩展程序"要用）
/// 同样必须 async：explorer.exe 从提权进程里拉起来时也可能卡上一会儿
#[tauri::command]
pub async fn browser_open_folder() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(crate::browsers::open_ext_folder)
        .await
        .map_err(|e| format!("启动资源管理器失败：{e}"))?
}


#[tauri::command]
pub fn open_path(path: String) {    let _ = Command::new("explorer")
        .arg(path)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}


#[tauri::command]
pub fn open_config_dir() {
    open_path(cfg::data_dir().to_string_lossy().to_string());
}


/// 在若干候选位置里找插件目录
pub fn extension_dir() -> Option<std::path::PathBuf> {
    let mut cands: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        let mut p = exe.clone();
        for _ in 0..4 {
            p.pop();
            cands.push(p.join("extension"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        cands.push(cwd.join("extension"));
        cands.push(cwd.join("../extension"));
    }
    cands.into_iter().find(|p| p.join("manifest.json").exists())
}


#[tauri::command]
pub fn open_extension_dir() -> Result<(), String> {
    match extension_dir() {
        Some(p) => {
            open_path(p.to_string_lossy().to_string());
            Ok(())
        }
        None => Err("找不到 plugin 目录，请手动打开项目的 extension 文件夹".into()),
    }
}


/// 提权重启的公共实现（命令入口与"开关管理员模式"共用）。
///
/// 拉起一个带 `--elevated` 标记的新实例，本进程让位退出。关键点：
/// - 必须把 `--elevated` 和 `--wait-pid` 传给新实例。
///   没有 `--elevated`：新实例走普通启动路径，会被单实例互斥体判定为
///   "重复启动"直接退出 —— 表现就是"点了没反应 / 闪退"。
///   没有 `--wait-pid`：新实例一起来就抢锁，而本进程还活着 → 抢不到锁，
///   只能轮询等待，接管会慢好几秒。
/// - 退出前要过 `exit_blocked`：这条路和托盘退出没有区别，不能当后门用。
fn restart_as_admin_inner(app: &AppHandle, shared: &Arc<Shared>) -> Result<(), String> {
    // 这条路会真的退出本进程 → 与托盘退出同等对待
    if let Some(why) = crate::discipline::exit_blocked(&shared.config()) {
        return Err(format!("{why}；重启会中断自律，请等这一段结束后再操作"));
    }
    spawn_elevated_self()?;
    // 延迟一小会儿再退出：让当前这次 invoke 的响应先发回前端，
    // 否则界面会先弹一个"调用失败"的红色提示，然后才重启。
    let h = app.clone();
    let sh = shared.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(350));
        // 走完整的退出清理，而不是只 stop_guard：
        //  - 遮罩线程会把被抬升/摘顶的第三方窗口还原，只杀进程就再也还原不回来；
        //  - 暂停过的媒体（SMTC）也要恢复，否则"以管理员身份重启"之后音乐一直是停的。
        crate::forcequit::cleanup_for_exit(&sh);
        h.exit(0);
    });
    Ok(())
}


#[tauri::command]
pub async fn restart_as_admin(app: AppHandle, shared: State<'_, Arc<Shared>>) -> Result<(), String> {
    // 必须 async + spawn_blocking：`ShellExecuteW(runas)` 在 UAC 弹窗停留期间不返回，
    // 用户可能几十秒不理它——同步命令跑在 Tauri 主线程上，整个界面（重绘、托盘菜单、
    // 轮询）会一起冻住。
    let shared = shared.inner().clone();
    tauri::async_runtime::spawn_blocking(move || restart_as_admin_inner(&app, &shared))
        .await
        .map_err(|_| "提权线程异常退出".to_string())?
}


/// 打开"总是以管理员身份运行"。开启后立刻提权重启一次（UAC 确认后生效）。
#[tauri::command]
pub async fn set_run_as_admin(
    app: AppHandle,
    shared: State<'_, Arc<Shared>>,
    enabled: bool,
) -> Result<(), String> {
    // 同上：这条路径里也会走 ShellExecuteW(runas)
    let shared = shared.inner().clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let mut c = shared.config();
        let before = c.settings.run_as_admin;
        let need_restart = enabled && !is_admin();
        // 只有"需要真重启"时才拦；单纯把开关关掉不重启，不该被纪律限制挡住
        if need_restart {
            if let Some(why) = crate::discipline::exit_blocked(&c) {
                return Err(format!("{why}；切换管理员模式要重启程序，请等这一段结束后再操作"));
            }
        }
        c.settings.run_as_admin = enabled;
        cfg::save(&c)?;
        if let Ok(mut w) = shared.cfg.write() {
            *w = c.clone();
        }
        if need_restart {
            if let Err(e) = restart_as_admin_inner(&app, &shared) {
                // 没提权成功就把开关退回去，避免"界面显示已开启、实际没生效"
                c.settings.run_as_admin = before;
                let _ = cfg::save(&c);
                if let Ok(mut w) = shared.cfg.write() {
                    *w = c;
                }
                return Err(e);
            }
        }
        Ok(())
    })
    .await
    .map_err(|_| "提权线程异常退出".to_string())?
}


const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

const RUN_VAL: &str = "KingOfFocus";

const TASK_NAME: &str = "King Of Focus";


fn add_run_entry(exe: &str) -> bool {
    Command::new("reg")
        .args([
            "add",
            RUN_KEY,
            "/v",
            RUN_VAL,
            "/t",
            "REG_SZ",
            "/d",
            &format!("\"{exe}\""),
            "/f",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}


fn remove_run_entry() {
    let _ = Command::new("reg")
        .args(["delete", RUN_KEY, "/v", RUN_VAL, "/f"])
        .creation_flags(CREATE_NO_WINDOW)
        .status();
}


/// 计划任务：登录时以**最高权限**启动，开机不弹 UAC。
///
/// 为什么需要它：HKCU 的 Run 项只能以当前用户权限启动，开机后跑的是一个
/// 普通权限实例；配置里就算写了"以管理员启动"，也只能在程序**起来之后**
/// 再弹 UAC 提权（用户还得点一次确认，托盘常驻时甚至根本走不到）。
/// 用 ONLOGON + `/RL HIGHEST` 的任务，开机就是管理员，一步到位。
fn add_scheduled_task(exe: &str) -> bool {
    Command::new("schtasks")
        .args([
            "/Create",
            "/TN",
            TASK_NAME,
            "/TR",
            &format!("\"{exe}\""),
            "/SC",
            "ONLOGON",
            "/RL",
            "HIGHEST",
            "/F",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map(|st| st.success())
        .unwrap_or(false)
}


fn remove_scheduled_task() {
    let _ = Command::new("schtasks")
        .args(["/Delete", "/TN", TASK_NAME, "/F"])
        .creation_flags(CREATE_NO_WINDOW)
        .status();
}


/// 统一的自启落地：Run 项 / 计划任务二选一，不会同时存在两条。
///
/// `want_admin` 为真且当前**确实是管理员**时才建计划任务 ——
/// 普通权限下 schtasks 会被拒绝，硬建只会每次启动都多一次失败调用。
pub fn apply_autostart(on: bool, want_admin: bool) -> Result<(), String> {
    let exe = match std::env::current_exe() {
        Ok(p) => p.to_string_lossy().to_string(),
        Err(_) => return Err("拿不到自己的路径，无法设置开机自启".into()),
    };
    if !on {
        remove_run_entry();
        if is_admin() {
            remove_scheduled_task();
        }
        return Ok(());
    }
    if want_admin && is_admin() && add_scheduled_task(&exe) {
        // 任务版就位后清掉 Run 项，避免同一台机器启动两次
        remove_run_entry();
        return Ok(());
    }
    if want_admin {
        // 没权限建任务：至少把旧的普通权限任务清掉，免得残留一条低权限自启
        remove_scheduled_task();
    }
    // 落到 Run 项是唯一还会失败的一步：组策略禁用 Run 键、杀软拦截 reg.exe 都会失败。
    // 以前返回值被丢弃，界面照样显示"已开启"，重启后并不自启。
    if add_run_entry(&exe) {
        Ok(())
    } else {
        Err("开机自启写入失败（可能被组策略或安全软件拦截）".into())
    }
}


#[tauri::command]
pub fn set_autostart(shared: State<'_, Arc<Shared>>, enabled: bool) -> Result<(), String> {
    let c = shared.config();
    apply_autostart(enabled, c.settings.run_as_admin)
}


/// 请**已经运行的那个实例**提权重启（由它自己写配置 + 弹 UAC）。
///
/// 第二个实例拿不到单实例锁时会走到这里：否则用户"开了管理员启动"、
/// 双击 exe，却因为托盘里那个普通权限实例还活着而永远拿不到管理员。
pub fn ask_peer_to_elevate(cfg: &Config) -> Result<String, String> {
    let url = format!("http://127.0.0.1:{}/api/elevate", cfg.settings.port);
    let body = crate::net::post_local(&url, "{}", std::time::Duration::from_millis(2500))?;
    let v: serde_json::Value =
        serde_json::from_str(&body).unwrap_or(serde_json::Value::Null);
    match v.get("ok").and_then(|x| x.as_bool()) {
        Some(true) => Ok(if v.get("already").and_then(|x| x.as_bool()) == Some(true) {
            "已在以管理员身份运行".into()
        } else {
            "已请正在运行的实例提权重启".into()
        }),
        _ => Err(v
            .get("why")
            .and_then(|x| x.as_str())
            .unwrap_or("正在运行的实例没有响应")
            .to_string()),
    }
}


#[tauri::command]
pub fn open_url(url: String) -> Result<(), String> {
    let u = url.trim();
    if !(u.starts_with("https://") || u.starts_with("http://")) {
        return Err("只支持 http / https 链接".into());
    }
    // 绝对不能走 `cmd /C start "" <url>`：cmd.exe 还会解析 & | ^ % 这些元字符。
    //  - 正常链接：`?a=1&b=2` 会被拆成两条命令，后半截当成命令去执行；
    //  - 被构造的链接：`https://x/&calc&` 直接就是命令注入。
    // 链接来源包括语录源 home、自动打开的目标、以及从备份/云端恢复回来的配置。
    // ShellExecuteW 直接交给 Shell 打开，没有这一层解析。
    let op = wide("open");
    let file = wide(u);
    let r = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1, // SW_SHOWNORMAL
        )
    };
    if r as usize <= 32 {
        return Err(format!("打开链接失败（ShellExecute 返回 {}）", r as usize));
    }
    Ok(())
}

/// 导出诊断信息（版本 / 环境 / 状态 / 日志尾巴 / 脱敏配置）
///
/// 为什么做成按钮而不是"让用户去 data 目录里找日志"：用户不是开发者，
/// 让他找文件、再把带密码的 config.json 发过来，既麻烦又危险。
/// 手动退出安全模式（改好规则之后点一下，立刻恢复拦截）
#[tauri::command]
pub fn safe_mode_leave() -> bool {
    crate::boot::leave();
    crate::logs::write("boot", "用户手动退出安全模式");
    false
}
