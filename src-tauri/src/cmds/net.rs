//! 云同步与自动更新。
//!
//! 从原来的 `cmds.rs`（2540 行）里拆出来的。命令本身一行没改，
//! 只是让"改遮罩的代码"和"改备份的代码"不再在同一个文件里互相踩。

use super::*;



// ---------------- 云同步 ----------------

fn after_sync(shared: &Shared, r: Result<String, String>) -> Result<String, String> {
    // 记账写入：只更新"上次同步时间/结果"，不能刷新 updated_at。
    // 用 update_config_quiet 保证"读-改-写"在锁里，不会把用户的设置改动抹掉。
    let _ = shared.update_config_quiet(|c| {
        match &r {
            Ok(m) => {
                // last_sync 只在成功时前进（和自动同步同一口径）
                c.settings.sync.last_sync = chrono::Local::now().timestamp();
                c.settings.sync.last_result = m.clone();
                c.settings.sync.last_error.clear();
            }
            Err(e) => c.settings.sync.last_error = e.clone(),
        }
        Ok(())
    });
    r
}


#[tauri::command]
pub fn sync_save(
    shared: State<'_, Arc<Shared>>,
    url: String,
    username: String,
    password: String,
    auto: bool,
    auto_minutes: u32,
    enabled: bool,
) -> Result<(), String> {
    let mut c = shared.config();
    // 留空 = 用默认地址。
    //
    // 以前这里直接存 trim 后的空串，于是用户"清空一下再保存"就把同步彻底弄死了：
    // 界面上还是显示着 placeholder 的地址，实际上 `url` 是空的。
    // 自定义地址原样保存（只 trim），绝不用默认值覆盖它。
    let url = url.trim().to_string();
    c.settings.sync.url = if url.is_empty() {
        crate::model::DEFAULT_SYNC_URL.to_string()
    } else {
        url
    };
    c.settings.sync.username = username;
    c.settings.sync.password = password;
    c.settings.sync.auto = auto;
    c.settings.sync.auto_minutes = auto_minutes.clamp(5, 1440);
    // 「启用」看的是**凭据是否齐全**：地址恒有值（默认），没有账号的匿名 PUT
    // 只会在每半小时失败一次，那不如老老实实标成未启用。
    c.settings.sync.enabled = enabled && !c.settings.sync.username.trim().is_empty();
    if c.settings.sync.device.trim().is_empty() {
        c.settings.sync.device = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "我的电脑".into());
    }
    cfg::save(&c)?;
    if let Ok(mut w) = shared.cfg.write() {
        *w = c;
    }
    Ok(())
}


#[tauri::command]
pub async fn sync_now(shared: State<'_, Arc<Shared>>) -> Result<String, String> {
    let shared = shared.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let r = crate::sync::smart(&shared);
        after_sync(&shared, r)
    })
    .await
    .map_err(|_| "同步线程异常退出".to_string())?
}


#[tauri::command]
pub async fn sync_upload(shared: State<'_, Arc<Shared>>) -> Result<String, String> {
    let shared = shared.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let r = crate::sync::upload(&shared);
        after_sync(&shared, r)
    })
    .await
    .map_err(|_| "同步线程异常退出".to_string())?
}


#[tauri::command]
pub async fn sync_download(shared: State<'_, Arc<Shared>>) -> Result<String, String> {
    let shared = shared.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let r = crate::sync::download(&shared);
        after_sync(&shared, r)
    })
    .await
    .map_err(|_| "同步线程异常退出".to_string())?
}



// ---------------- 自动更新 ----------------

// 注意：以下命令都碰网络，必须是 async + spawn_blocking。
// 同步命令跑在 Tauri 主线程上，网络一慢就把整个界面冻住（点哪都没反应），
// 启动时的自动更新检查就踩过这个坑。
#[tauri::command]
pub async fn update_check(
    shared: State<'_, Arc<Shared>>,
    token: Option<String>,
) -> Result<Value, String> {
    let shared = shared.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        // 只用这份配置去发请求，绝不拿它回写：`update::check` 最长要 12 秒，
        // 这期间后台加的积分、买的解锁、用户改的设置都会在这份快照里缺席。
        // 以前直接把它落盘并覆盖内存，等于把 12 秒内的所有改动静默回滚。
        let mut c = shared.config();
        // 用户可能刚把令牌粘进输入框就点了「立即检查」：先用上它，别逼他先去保存
        if let Some(t) = token {
            let t = t.trim().to_string();
            if !t.is_empty() && t != c.settings.update.token {
                c.settings.update.token = t.clone();
                let _ = shared.update_config(|live| {
                    live.settings.update.token = t;
                    Ok(())
                });
            }
        }
        let v = crate::update::check(&c.settings.update);
        crate::logs::write(
            "update",
            &format!(
                "检查更新：ok={} 最新={} 本机={} {}",
                v.get("ok").and_then(|x| x.as_bool()).unwrap_or(false),
                v.get("latest").and_then(|x| x.as_str()).unwrap_or("—"),
                v.get("current").and_then(|x| x.as_str()).unwrap_or("—"),
                v.get("error").and_then(|x| x.as_str()).unwrap_or("")
            ),
        );
        // 顺手把清单里的三端版本存下来：关于页要显示「手机端 / 插件最新是多少」，
        // 不该为此再打一次网络请求（那还会多消耗一次 API 额度）。
        // 解析失败就保持原值，不覆盖已有缓存。
        let plats = v.get("platforms").cloned().unwrap_or(serde_json::Value::Null);
        if plats.as_object().map(|m| !m.is_empty()).unwrap_or(false) {
            if let Ok(map) = serde_json::from_value::<
                std::collections::BTreeMap<String, crate::model::PlatformVer>,
            >(plats)
            {
                let _ = shared.update_config_quiet(|live| {
                    live.settings.update.platforms = map;
                    Ok(())
                });
            }
        }
        // 记账写入：只更新"上次检查时间"，而且是在**当前**配置上改，
        // 不是把 12 秒前的快照写回去。检查时间不是用户改的配置，
        // 所以用 save_quiet，别把 updated_at 顶上去。
        let _ = shared.update_config_quiet(|live| {
            live.settings.update.last_check = chrono::Local::now().timestamp();
            Ok(())
        });
        v
    })
    .await
    .map_err(|_| "更新检查线程异常退出".to_string())
}


#[tauri::command]
pub async fn update_quota(shared: State<'_, Arc<Shared>>) -> Result<Value, String> {
    let shared = shared.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let c = shared.config();
        match crate::update::quota(&c.settings.update.token) {
            Ok((rem, lim)) => json!({ "ok": true, "remaining": rem, "limit": lim }),
            Err(e) => json!({ "ok": false, "error": e }),
        }
    })
    .await
    .map_err(|_| "额度查询线程异常退出".to_string())
}


#[tauri::command]
pub fn update_save(
    shared: State<'_, Arc<Shared>>,
    token: Option<String>,
    enabled: Option<bool>,
    skip: Option<String>,
) -> Result<(), String> {
    let mut c = shared.config();
    if let Some(t) = token {
        c.settings.update.token = t.trim().to_string();
    }
    if let Some(e) = enabled {
        c.settings.update.enabled = e;
    }
    if let Some(s) = skip {
        c.settings.update.skipped_version = s;
    }
    cfg::save(&c)?;
    if let Ok(mut w) = shared.cfg.write() {
        *w = c;
    }
    Ok(())
}


#[tauri::command]
pub async fn update_download(
    app: AppHandle,
    url: String,
    name: String,
    size: Option<u64>,
    sha256: Option<String>,
) -> Result<String, String> {
    // 下载是阻塞 IO，放阻塞线程池，别占着异步运行时
    let expected = size.unwrap_or(0);
    tauri::async_runtime::spawn_blocking(move || {
        crate::update::download(&app, &url, &name, expected, sha256.as_deref())
    })
    .await
    .map_err(|_| "下载线程异常退出".to_string())?
}


#[tauri::command]
pub fn update_apply(
    app: AppHandle,
    shared: State<'_, Arc<Shared>>,
    installer: String,
) -> Result<(), String> {
    // 自动更新会退出进程并让安装脚本 taskkill 掉它 → 同样不能绕过"自律期间不许退出"。
    // 而且守护进程会在安装期间不断把旧版本拉起来，装上又被打断，两头都不落好。
    if let Some(why) = crate::discipline::exit_blocked(&shared.config()) {
        return Err(format!("{why}；更新需要退出程序，请等这一段结束后再更新"));
    }
    crate::update::apply(&app, &installer, &shared)
}
