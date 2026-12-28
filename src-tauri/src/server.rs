//! 供浏览器扩展使用的本地 HTTP 服务（只监听 127.0.0.1）

use crate::sched;
use crate::shared::Shared;
use serde_json::json;
use std::io::Read;
use std::sync::Arc;
use std::thread;
use tauri::Manager;
use tiny_http::{Header, Method, Request, Response, Server};

pub fn start(app: tauri::AppHandle, shared: Arc<Shared>) {
    thread::spawn(move || {
        let port = shared.config().settings.port;
        let addr = format!("127.0.0.1:{port}");
        let server = match Server::http(&addr) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("[扩展服务] 端口 {port} 启动失败: {e}（可能被占用）");
                return;
            }
        };
        println!("[King Of Focus] 扩展服务已监听 http://{addr}");
        // 每个请求单独一个线程：本地服务里有些处理会读盘（扫浏览器配置档），
        // 单线程轮询会让"某个慢请求"堵住后面的心跳，插件就会被误判成掉线。
        for request in server.incoming_requests() {
            let app = app.clone();
            let shared = shared.clone();
            thread::spawn(move || handle(&app, &shared, request));
        }
    });
}

/// 本地接口请求体的上限（字节）。
///
/// 这几个接口只收一个小 JSON（心跳 / 上报 / 调试），正常不超过 2 KB。
/// 以前是 `read_to_string` 直接读到底：本机任意进程往 127.0.0.1:端口 灌一个
/// 几百 MB 的 body，主程序就会跟着吃满内存（是"能被打挂"的程度，不只是慢）。
/// 这里统一截断到 64 KB——超过的部分对业务毫无意义，直接丢掉。
const MAX_BODY: u64 = 64 * 1024;

fn read_capped<R: std::io::Read>(r: R) -> String {
    let mut buf: Vec<u8> = Vec::new();
    let _ = r.take(MAX_BODY).read_to_end(&mut buf);
    // 用 lossy：截断点可能正好落在多字节字符中间，
    // read_to_string 会整段报错、等于把这条请求丢了；替换成 U+FFFD 更合适。
    String::from_utf8_lossy(&buf).into_owned()
}

fn read_body(req: &mut Request) -> String {
    read_capped(req.as_reader())
}

fn origin_of(req: &Request) -> Option<String> {
    req.headers()
        .iter()
        .find(|h| h.field.equiv("Origin"))
        .map(|h| h.value.as_str().to_string())
}

fn is_ext_origin(v: &str) -> bool {
    let l = v.to_ascii_lowercase();
    l.starts_with("chrome-extension://") || l.starts_with("moz-extension://")
}

/// 允许改状态的请求来源？
///
/// 网页发起的跨源请求一定带 `Origin: http(s)://…`，而扩展带的是
/// `chrome-extension://…`。没有 Origin 的（curl / 本机脚本）照常放行 ——
/// 本机进程本来就能直接改配置，挡它没有意义。
fn origin_ok(req: &Request) -> bool {
    match origin_of(req) {
        None => true,
        Some(o) => is_ext_origin(&o),
    }
}

fn add_cors<W: std::io::Write + std::io::Read>(origin: Option<String>, resp: &mut Response<W>) {
    let mut headers: Vec<(&str, String)> = vec![("Cache-Control", "no-store".into())];
    // 只对扩展来源回 ACAO，而且是"精确回显"而不是 `*`：
    // `*` 会让任意网页都能读到 /api/state（完整规则名单 + 是否管理员）。
    if let Some(o) = origin.filter(|o| is_ext_origin(o)) {
        headers.push(("Access-Control-Allow-Origin", o));
        headers.push(("Vary", "Origin".into()));
        headers.push(("Access-Control-Allow-Headers", "*".into()));
        headers.push(("Access-Control-Allow-Methods", "GET, POST, OPTIONS".into()));
    }
    for (k, v) in headers {
        if let Ok(h) = Header::from_bytes(k.as_bytes(), v.as_bytes()) {
            let _ = resp.add_header(h);
        }
    }
}

fn reply(req: Request, code: u16, body: String) {
    let origin = origin_of(&req);
    let mut resp = Response::from_string(body).with_status_code(code);
    add_cors(origin, &mut resp);
    let _ = req.respond(resp);
}

fn handle(app: &tauri::AppHandle, shared: &Arc<Shared>, mut req: Request) {
    let url = req.url().to_string();
    let path = url.split('?').next().unwrap_or("").to_string();

    if *req.method() == Method::Options {
        let origin = origin_of(&req);
        let mut resp = Response::empty(204);
        add_cors(origin, &mut resp);
        let _ = req.respond(resp);
        return;
    }

    // 会改状态（关浏览器 / 弹通知抢焦点 / 触发提权）的三个接口必须先验来源。
    // 以前它们对所有来源开放，任何网页一句 fetch 就能：
    //  - 往 /api/heartbeat 灌心跳 → 浏览器守护以为插件在跑，整道防线失效；
    //  - 往 /api/report 灌上报 → 弹通知、抢焦点、污染拦截记录。
    let state_changing = matches!(path.as_str(), "/api/heartbeat" | "/api/report" | "/api/elevate");
    if state_changing && !origin_ok(&req) {
        reply(req, 403, json!({"error": "origin not allowed"}).to_string());
        return;
    }

    match path.as_str() {
        "/api/ping" => reply(req, 200, json!({"ok": true, "app": "King Of Focus", "v": 1}).to_string()),
        // 第二个实例发现"已经有一个普通权限的我在跑、而设置要求管理员"时调这里。
        // 由**正在跑的那个**去提权重启，避免出现"新实例抢不到锁就静默退出、
        // 用户以为开了管理员却永远是普通权限"的死角。
        "/api/elevate" => {
            let cfg = shared.config();
            if crate::proc::is_admin() {
                reply(req, 200, json!({"ok": true, "already": true}).to_string());
            } else if let Some(why) = crate::discipline::exit_blocked(&cfg) {
                reply(req, 200, json!({"ok": false, "why": why}).to_string());
            } else {
                let saved = shared.update_config(|c| {
                    c.settings.run_as_admin = true;
                    Ok(())
                });
                match saved.and_then(|_| crate::cmds::spawn_elevated_self()) {
                    Ok(()) => {
                        reply(req, 200, json!({"ok": true, "restarting": true}).to_string());
                        // 让响应先发出去，再把当前实例关掉，把锁让给提权副本
                        let app2 = app.clone();
                        let sh2 = shared.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(std::time::Duration::from_millis(350));
                            // 和托盘退出同一条清理链：还原被遮罩动过的窗口、恢复媒体、落盘统计
                            crate::forcequit::cleanup_for_exit(&sh2);
                            app2.exit(0);
                        });
                    }
                    Err(e) => reply(req, 200, json!({"ok": false, "why": e}).to_string()),
                }
            }
        }
        // 仅 KOF_DEBUG=1 时开放，供自动化验收脚本驱动遮罩（与 UI 走同一函数）
        "/api/debug/mask" => {
            if std::env::var("KOF_DEBUG").as_deref() != Ok("1") {
                reply(req, 403, json!({"error": "debug disabled"}).to_string())
            } else {
                let on = !url.contains("off=1");
                let m = &*shared.mask;
                if on {
                    match crate::cmds::mask_test_inner(app, shared) {
                        Ok(v) => reply(req, 200, json!({"ok": true, "testing": v}).to_string()),
                        Err(e) => reply(req, 500, json!({"error": e}).to_string()),
                    }
                } else {
                    m.on.store(false, std::sync::atomic::Ordering::Relaxed);
                    reply(req, 200, json!({"ok": true, "testing": false}).to_string())
                }
            }
        }
        "/api/debug/flyout" => {
            if std::env::var("KOF_DEBUG").as_deref() != Ok("1") {
                reply(req, 403, json!({"error": "debug disabled"}).to_string())
            } else {
                reply(
                    req,
                    200,
                    json!({
                        "open": crate::mask::flyout_open_now(),
                        "flyoutHits": crate::mask::FLYOUT_HITS.load(std::sync::atomic::Ordering::Relaxed),
                        "flyoutCover": crate::mask::FLYOUT_COVER.load(std::sync::atomic::Ordering::Relaxed),
                        "passWins": crate::mask::PASS_WINS.load(std::sync::atomic::Ordering::Relaxed),
                        "drop": crate::mask::RAISE_DROP.load(std::sync::atomic::Ordering::Relaxed),
                    })
                    .to_string(),
                )
            }
        }
        "/api/debug/testmode" => {
            if std::env::var("KOF_DEBUG").as_deref() != Ok("1") {
                reply(req, 403, json!({"error": "debug disabled"}).to_string())
            } else {
                let res = if url.contains("enter=1") {
                    crate::cmds::test_mode_enter_impl(shared)
                } else {
                    crate::cmds::test_mode_exit_impl(shared, url.contains("keep=1"))
                };
                match res {
                    Ok(v) => reply(req, 200, v.to_string()),
                    Err(e) => reply(req, 500, json!({"error": e}).to_string()),
                }
            }
        }
        "/api/debug/start" => {
            if std::env::var("KOF_DEBUG").as_deref() != Ok("1") {
                reply(req, 403, json!({"error": "debug disabled"}).to_string())
            } else {
                let pid = url
                    .split("pid=")
                    .nth(1)
                    .and_then(|v| v.split('&').next())
                    .and_then(|v| v.parse::<u32>().ok())
                    .unwrap_or(0);
                match crate::proc::find_window_by_pid(pid) {
                    Some(h) => {
                        let m = &*shared.mask;
                        m.test_lock.store(false, std::sync::atomic::Ordering::Relaxed);
                        m.target.store(h as isize, std::sync::atomic::Ordering::Relaxed);
                        m.target_pid.store(pid, std::sync::atomic::Ordering::Relaxed);
                        m.manual_hwnd.store(h as isize, std::sync::atomic::Ordering::Relaxed);
                        m.painted.store(false, std::sync::atomic::Ordering::Relaxed);
                        m.on.store(true, std::sync::atomic::Ordering::Relaxed);
                        reply(req, 200, json!({"ok": true, "hwnd": h as isize, "pid": pid}).to_string())
                    }
                    None => reply(req, 404, json!({"error": "找不到该进程的窗口"}).to_string()),
                }
            }
        }
        "/api/debug/events" => {
            if std::env::var("KOF_DEBUG").as_deref() != Ok("1") {
                reply(req, 403, json!({"error": "debug disabled"}).to_string())
            } else {
                let evs = shared
                    .rt
                    .lock()
                    .map(|rt| rt.events.iter().cloned().collect::<Vec<_>>())
                    .unwrap_or_default();
                reply(req, 200, json!({ "events": evs }).to_string())
            }
        }
        "/api/debug/update" => {
            if std::env::var("KOF_DEBUG").as_deref() != Ok("1") {
                reply(req, 403, json!({"error": "debug disabled"}).to_string())
            } else {
                let c = shared.config();
                reply(req, 200, crate::update::check(&c.settings.update).to_string())
            }
        }
        "/api/debug/ext" => {
            if std::env::var("KOF_DEBUG").as_deref() != Ok("1") {
                reply(req, 403, json!({"error": "debug disabled"}).to_string())
            } else {
                // ?open=<浏览器key> 时真的执行"打开扩展页"，便于端到端验证
                // 注意：路由已经把 query 剥给 `path` 了，要用原始 `url` 取参数
                let open_key = url
                    .split_once("open=")
                    .map(|(_, v)| v.split('&').next().unwrap_or("").to_string())
                    .filter(|k| !k.is_empty());
                if let Some(key) = open_key {
                    match crate::browsers::open_ext_page(&key) {
                        Ok(msg) => reply(req, 200, json!({"ok": true, "msg": msg}).to_string()),
                        Err(e) => reply(req, 200, json!({"ok": false, "err": e}).to_string()),
                    }
                } else {
                    let loc = crate::browsers::ext_location();
                    reply(req, 200, serde_json::to_string(&loc).unwrap_or_default())
                }
            }
        }
        "/api/debug/browsers" => {
            if std::env::var("KOF_DEBUG").as_deref() != Ok("1") {
                reply(req, 403, json!({"error": "debug disabled"}).to_string())
            } else {
                let list = crate::browsers::scan(true);
                reply(req, 200, json!({"list": list}).to_string())
            }
        }
        "/api/debug/browsers_probe" => {
            if std::env::var("KOF_DEBUG").as_deref() != Ok("1") {
                reply(req, 403, json!({"error": "debug disabled"}).to_string())
            } else {
                let p = url
                    .split("path=")
                    .nth(1)
                    .map(|v| percent_decode(v.split('&').next().unwrap_or("")))
                    .unwrap_or_default();
                let hits = crate::browsers::probe_profiles(&p);
                reply(req, 200, json!({"hits": hits}).to_string())
            }
        }
        "/api/debug/maskpreview" => {
            if std::env::var("KOF_DEBUG").as_deref() != Ok("1") {
                reply(req, 403, json!({"error": "debug disabled"}).to_string())
            } else {
                match crate::cmds::mask_test_inner(&app, shared) {
                    Ok(v) => reply(req, 200, json!({"ok": true, "preview": v}).to_string()),
                    Err(e) => reply(req, 500, json!({"error": e}).to_string()),
                }
            }
        }
        "/api/debug/maskcfg" => {
            // 供自动化验收脚本设置遮罩参数（与 UI 走同一套运行态）
            if std::env::var("KOF_DEBUG").as_deref() != Ok("1") {
                reply(req, 403, json!({"error": "debug disabled"}).to_string())
            } else {
                let m = &*shared.mask;
                let q = |k: &str| -> Option<i64> {
                    url.split(k)
                        .nth(1)
                        .and_then(|v| v.split('&').next())
                        .and_then(|v| v.parse::<i64>().ok())
                };
                if let Some(v) = q("opacity=") {
                    m.opacity.store(v.clamp(0, 100) as u8, std::sync::atomic::Ordering::Relaxed);
                }
                if let Some(v) = q("follow=") {
                    m.follow.store(v != 0, std::sync::atomic::Ordering::Relaxed);
                }
                if let Some(v) = q("blockclick=") {
                    m.block_click.store(v != 0, std::sync::atomic::Ordering::Relaxed);
                }
                crate::mask::wake();
                reply(
                    req,
                    200,
                    json!({
                        "ok": true,
                        "opacity": m.opacity.load(std::sync::atomic::Ordering::Relaxed),
                        "follow": m.follow.load(std::sync::atomic::Ordering::Relaxed),
                        "blockClick": m.block_click.load(std::sync::atomic::Ordering::Relaxed),
                    })
                    .to_string(),
                )
            }
        }
        "/api/debug/maskon" | "/api/debug/maskoff" => {
            if std::env::var("KOF_DEBUG").as_deref() != Ok("1") {
                reply(req, 403, json!({"error": "debug disabled"}).to_string())
            } else {
                let on = path.ends_with("maskon");
                let m = &*shared.mask;
                m.test_lock.store(false, std::sync::atomic::Ordering::Relaxed);
                m.on.store(on, std::sync::atomic::Ordering::Relaxed);
                crate::mask::wake();
                reply(req, 200, json!({"ok": true, "on": on}).to_string())
            }
        }
        "/api/debug/follow" => {
            if std::env::var("KOF_DEBUG").as_deref() != Ok("1") {
                reply(req, 403, json!({"error": "debug disabled"}).to_string())
            } else {
                let h = url
                    .split("hwnd=")
                    .nth(1)
                    .and_then(|v| v.split('&').next())
                    .and_then(|v| isize::from_str_radix(v.trim_start_matches("0x"), 16).ok())
                    .unwrap_or(0);
                crate::mask::FOLLOW_OVERRIDE.store(h, std::sync::atomic::Ordering::Relaxed);
                reply(req, 200, json!({"ok": true, "follow": h}).to_string())
            }
        }
        "/api/debug/front" => {
            // 仅测试用：把主窗口拉到前台，用来验证"遮罩对自身是否生效"
            if std::env::var("KOF_DEBUG").as_deref() != Ok("1") {
                reply(req, 403, json!({"error": "debug disabled"}).to_string())
            } else {
                let mut h = 0isize;
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.unminimize();
                    let _ = w.show();
                    let _ = w.set_focus();
                    if let Ok(x) = w.hwnd() {
                        h = x.0 as isize;
                    }
                }
                reply(req, 200, json!({"ok": true, "hwnd": h}).to_string())
            }
        }
        "/api/debug/diag" => {
            if std::env::var("KOF_DEBUG").as_deref() != Ok("1") {
                reply(req, 403, json!({"error": "debug disabled"}).to_string())
            } else {
                let d = crate::mask::DIAG
                    .lock()
                    .map(|s| s.clone())
                    .unwrap_or_default();
                reply(req, 200, json!({"diag": d, "maskOn": shared.mask.on.load(std::sync::atomic::Ordering::Relaxed)}).to_string())
            }
        }
        "/api/state" => reply(req, 200, state_json(shared)),
        "/api/heartbeat" => {
            let body = read_body(&mut req);
            let v = serde_json::from_str::<serde_json::Value>(&body).unwrap_or(serde_json::Value::Null);
            let browser = v
                .get("browser")
                .and_then(|b| b.as_str())
                .unwrap_or("unknown")
                .to_string();
            let url = v.get("url").and_then(|b| b.as_str()).unwrap_or("").to_string();
            let title = v.get("title").and_then(|b| b.as_str()).unwrap_or("").to_string();
            // 给浏览器巡检留一份心跳镜像：能发心跳就是"插件确实在跑"的活证据
            crate::browsers::note_heartbeat(&browser);
            if let Ok(mut rt) = shared.rt.lock() {
                rt.hb_ts = chrono::Local::now().timestamp();
                rt.hb_browser = browser;
                if !url.is_empty() {
                    rt.site_url = url;
                    rt.site_title = title;
                    rt.site_ts = rt.hb_ts;
                }
            }
            reply(req, 200, json!({"ok": true}).to_string())
        }
        "/api/report" => {
            let body = read_body(&mut req);
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) {
                let url = v.get("url").and_then(|x| x.as_str()).unwrap_or("?").to_string();
                let rule = v.get("rule").and_then(|x| x.as_str()).unwrap_or("网站自律规则").to_string();
                shared.log("site", url.clone(), rule.clone(), "浏览器插件拦截".into());
                // 先弹通知，插件端会在收到响应后延迟几百毫秒再关页面
                crate::notify::blocked_site(app, &url, &rule);
                crate::focus::note_block(shared, "site", &crate::stats::domain_of(&url), &url, &rule);
                // 网页被拦 → 同样把主程序拉到前台首页
                crate::monitor::focus_main(app, shared);
            }
            reply(req, 200, json!({"ok": true}).to_string())
        }
        "/" => reply(
            req,
            200,
            json!({
                "app": "King Of Focus",
                "usage": "浏览器扩展通过 /api/state 获取当前生效的网站规则",
                "endpoints": ["/api/ping", "/api/state", "/api/heartbeat", "/api/report"]
            })
            .to_string(),
        ),
        _ => reply(req, 404, json!({"error": "not found"}).to_string()),
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i + 2 < b.len() {
        if b[i] == b'%' {
            // 按**字节**取两位十六进制。直接切 &str 会在 `%` 后面跟中文时
            // 落在字符中间 panic（"byte index N is not a char boundary"）。
            let hex = [b[i + 1], b[i + 2]];
            let digits = std::str::from_utf8(&hex).ok();
            if let Some(d) = digits {
                if let Ok(v) = u8::from_str_radix(d, 16) {
                    out.push(v);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(b[i]);
        i += 1;
    }
    while i < b.len() {
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn state_json(shared: &Shared) -> String {
    let cfg = shared.config();
    let now = sched::now_local();
    // 新标签页用：今天的目标与进度（只读聚合，20 秒缓存）
    let brief = crate::focus::today_brief(shared);
    // 关键：判定口径必须和 monitor.rs（真正在拦软件的那份）完全一致。
    // 以前这里只看"规则自己的时间表"，把「自律时段接管」和「休息段整体暂停」漏掉了，
    // 结果就是：自律时段里主程序在拦软件，插件却一条规则都收不到，
    // 网站自律规则（抖音等）照常能看。
    let dstate = crate::discipline::state(&cfg, &now);
    let active = crate::discipline::active_rules(&cfg, &now, &dstate);
    let rules: Vec<serde_json::Value> = active
        .iter()
        .map(|l| {
            json!({
                "name": l.name,
                "mode": l.mode,
                "sites": l.sites.iter().map(|s| s.pattern.clone()).collect::<Vec<String>>(),
                "exceptions": l.exceptions,
            })
        })
        .collect();
    // 下一个"状态翻转"还有多少秒：插件据此在边界那一刻立刻重拉一次，
    // 而不是傻等自己的 12 秒轮询（休息结束后的那几秒最容易"还在放行"）。
    let next_change = cfg
        .rules
        .iter()
        .filter(|l| l.enabled)
        .filter_map(|l| sched::seconds_until_change(&l.schedule, &now))
        .chain(crate::clock::seconds_until_change(&cfg))
        .min()
        .unwrap_or(0);
    let (sweep_seq, clock_left) = match shared.rt.lock() {
        Ok(rt) => (rt.sweep_seq, rt.clock_left),
        Err(_) => (0, 0),
    };
    // 语录在运行态里（每段时间会换一条），没法在 json! 里写块表达式
    let (quote_text, quote_from) = shared
        .rt
        .lock()
        .map(|rt| (rt.quote.clone(), rt.quote_from.clone()))
        .unwrap_or_default();
    json!({
        "active": !rules.is_empty(),
        // 遮罩是否生效：以前这里写死 false，插件/脚本读到的永远是"没开"。
        // 口径与 get_state 一致：用户意向 OR 自律时段自动接管。
        "maskOn": shared.mask.on.load(std::sync::atomic::Ordering::Relaxed)
            || (cfg.settings.mask.follow_schedule
                && shared.mask.schedule_on.load(std::sync::atomic::Ordering::Relaxed)),
        "rules": rules,
        // 自律时段接管中：插件据此知道"现在不是按规则自己的时间表在拦"
        "clockOn": dstate.clock_on,
        "clockBreak": dstate.clock_break,
        // 本阶段（专注/休息）还剩多少秒：拦截页拿它做倒计时
        "clockLeft": clock_left,
        // 休息结束收尾：网页侧由插件按标签页执行（应用侧在 monitor 里做）
        "sweep": {
            "enabled": cfg.settings.sweep.enabled,
            "mode": cfg.settings.sweep.mode_norm(),
        },
        // 每发生一次「休息 → 学习」就 +1；插件比对它才知道边界发生了
        "sweepSeq": sweep_seq,
        // 距下一次状态翻转的秒数（0 = 没有计划）
        "nextChange": next_change,
        // 插件据此决定：只关标签页，还是连整个浏览器窗口一起关
        "siteCloseBrowser": cfg.settings.site_close_browser,
        // 演练模式：插件只上报、不写 DNR、不关页面。
        // 以前这个字段没导出，界面写着"只记录不真的关闭"，插件却照关不误。
        "dryRun": cfg.settings.dry_run,
        // 新标签页要显示的"今天"：目标、已专注、计划。插件只做展示，不参与判定。
        "today": {
            "goal": brief.get("goal").cloned().unwrap_or(serde_json::Value::Null),
            "goalState": brief.get("goalState").cloned().unwrap_or(serde_json::Value::Null),
            "onMin": brief.get("onMin").cloned().unwrap_or(serde_json::json!(0)),
            "planMin": brief.get("planMin").cloned().unwrap_or(serde_json::json!(0)),
            "goalTotal": brief.get("goalTotal").cloned().unwrap_or(serde_json::json!(0)),
            "goalDone": brief.get("goalDone").cloned().unwrap_or(serde_json::json!(0)),
            // 语录在运行态里（每段时间会换一条），不在 brief 里
            "quote": { "text": quote_text, "from": quote_from },
        },
        // 插件按这个值切中英文（跟随软件设置页里的选择）
        "lang": cfg.settings.lang,
        // 正在运行的这个实例是不是管理员（新实例据此决定要不要请它提权）
        "admin": crate::proc::is_admin(),
        "serverTime": chrono::Local::now().timestamp(),
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Config;

    /// `/api/state` 里的 maskOn 必须反映真实运行态。
    /// 早期这里写死 `false`，插件/脚本永远读到"遮罩没开"。
    #[test]
    fn state_reports_real_mask_switch() {
        let shared = Shared::new(Config::default());

        shared.mask.on.store(false, std::sync::atomic::Ordering::Relaxed);
        let v: serde_json::Value = serde_json::from_str(&state_json(&shared)).unwrap();
        assert_eq!(v["maskOn"], serde_json::json!(false));

        shared.mask.on.store(true, std::sync::atomic::Ordering::Relaxed);
        let v: serde_json::Value = serde_json::from_str(&state_json(&shared)).unwrap();
        assert_eq!(v["maskOn"], serde_json::json!(true));

        // 自律接管：用户没开遮罩（on=false），但跟随自律时段且时段生效 → 遮罩实际是开着的
        let mut c = Config::default();
        c.settings.mask.follow_schedule = true;
        let shared = Shared::new(c);
        shared.mask.on.store(false, std::sync::atomic::Ordering::Relaxed);
        shared.mask.schedule_on.store(true, std::sync::atomic::Ordering::Relaxed);
        let v: serde_json::Value = serde_json::from_str(&state_json(&shared)).unwrap();
        assert_eq!(v["maskOn"], serde_json::json!(true), "自律接管时 maskOn 也必须为真");
    }

    /// 本地接口的请求体必须**有上限**：以前直接 read_to_string，
    /// 本机任意进程灌一个几百 MB 的 body 就能把主程序吃满内存。
    #[test]
    fn body_is_capped_and_never_panics_on_cut_utf8() {
        let big = vec![b'a'; 200 * 1024];
        assert_eq!(read_capped(&big[..]).len(), MAX_BODY as usize, "超出部分要截掉");

        // 多字节字符被截断在中间：不能整个丢包，也不能 panic
        let mut s = String::new();
        for _ in 0..(MAX_BODY as usize / 3) {
            s.push('王');   // 3 字节一个
        }
        let got = read_capped(s.as_bytes());
        assert!(got.len() >= MAX_BODY as usize - 3, "截断后仍要保留绝大部分内容");
        assert!(got.contains('王'), "内容不应被整段丢弃");
    }

    /// 网页收尾的契约：插件靠这四个字段决定"现在是不是边界、该用哪种方式"。
    /// 少一个就会退回"最多慢 12 秒"甚至完全不收尾。
    #[test]
    fn state_exposes_sweep_contract() {
        let mut c = Config::default();
        c.settings.sweep.enabled = true;
        c.settings.sweep.mode = "hard".into();
        let shared = Shared::new(c);
        if let Ok(mut rt) = shared.rt.lock() {
            rt.sweep_seq = 7;
            rt.clock_left = 123;
        }
        let v: serde_json::Value = serde_json::from_str(&state_json(&shared)).unwrap();
        assert_eq!(v["sweep"]["enabled"], serde_json::json!(true));
        assert_eq!(v["sweep"]["mode"], serde_json::json!("hard"));
        assert_eq!(v["sweepSeq"], serde_json::json!(7));
        assert_eq!(v["clockLeft"], serde_json::json!(123));
        assert!(v.get("nextChange").is_some(), "nextChange 必须存在（插件要按它定时）");
    }

    /// 没配任何规则时段时，插件应该收到 active=false（否则会误拦全站）
    #[test]
    fn state_inactive_without_rules() {        let shared = Shared::new(Config::default());
        let v: serde_json::Value = serde_json::from_str(&state_json(&shared)).unwrap();
        assert_eq!(v["active"], serde_json::json!(false));
        assert_eq!(v["rules"].as_array().map(|a| a.len()), Some(0));
    }
}
