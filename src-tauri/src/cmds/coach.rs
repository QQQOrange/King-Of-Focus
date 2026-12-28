//! 教练式功能：睡眠锁、积分、首用向导、周复盘、段目标、分心记录。
//!
//! 从原来的 `cmds.rs`（2540 行）里拆出来的。命令本身一行没改，
//! 只是让"改遮罩的代码"和"改备份的代码"不再在同一个文件里互相踩。

use super::*;


/// 睡眠状态（锁屏窗口每秒轮询；主界面也用）
#[tauri::command]
pub fn sleep_state(shared: State<'_, Arc<Shared>>) -> Value {
    let cfg = shared.config();
    let mut v = crate::sleep::snapshot(&shared).to_json(&cfg);
    if let Some(o) = v.as_object_mut() {
        o.insert("uptime".into(), json!(crate::sleep::uptime_secs()));
        o.insert("text".into(), json!(crate::sleep::summary(&shared)));
        o.insert("lang".into(), json!(cfg.settings.lang));
        o.insert("testMode".into(), json!(crate::testmode::on()));
        o.insert("dryRun".into(), json!(cfg.settings.dry_run));
    }
    v
}


/// 用积分解锁睡眠时段（锁屏窗口上的那个按钮）
#[tauri::command]
pub fn sleep_unlock(shared: State<'_, Arc<Shared>>, minutes: Option<u32>) -> Result<Value, String> {
    crate::sleep::unlock(&shared, minutes.unwrap_or(0))
}


/// 换一条语录：按指定来源**立刻**取一条。
///
/// 返回值刻意不用 `Err` 表示失败——"网络挂了"和"这句没过正向过滤"都是
/// 正常业务结果，界面要靠它决定"退到本地池"并给用户一个明确的说明。
/// 只有"这个来源根本不存在"才走 Err（那是真 bug）。
#[tauri::command]
pub fn quote_fetch(shared: State<'_, Arc<Shared>>, id: String) -> Result<Value, String> {
    let cfg = shared.config();
    let feed = crate::quotes::feed_by_id(&cfg, &id).ok_or_else(|| "没有这个语录来源".to_string())?;
    if feed.kind == "local" {
        // 本地源不联网：内置池在前端（离线也要能立刻换），这里只报告类型
        return Ok(json!({"ok": false, "reason": "local", "feed": feed.id}));
    }
    match crate::quotes::fetch_feed(&feed) {
        Some((text, from)) => {
            // 顺手同步给 HUD，并落盘当"最后一次联网结果"，下次启动第一屏就是它
            crate::quotes::set_quote(&shared, text.clone(), from.clone());
            crate::quotes::save_cache(&text, &from);
            Ok(json!({
                "ok": true,
                "text": text,
                "from": from,
                "feed": feed.id,
                "feedName": feed.name,
                "home": feed.home,
            }))
        }
        None => Ok(json!({"ok": false, "reason": "offline", "feed": feed.id})),
    }
}


/// 用积分强行解锁
#[tauri::command]
pub fn points_unlock(shared: State<'_, Arc<Shared>>, minutes: u32) -> Result<Value, String> {
    let minutes = minutes.clamp(1, 120);
    // 校验 + 扣分 + 记解锁时间全部在配置写锁里完成，避免"读快照 → 保存"期间
    // 被后台加分/另一次解锁覆盖（非原子写回）。
    let (spent, balance, until) = shared.update_config(|c| {
        // 没有在进行中的自律时段时不允许兑换，避免白花积分
        let info = crate::discipline::lock_info(c);
        if !info.locked {
            let now = crate::sched::now_local();
            let d = crate::discipline::state(c, &now);
            // 自律时段（专注段）也算"正在进行"，口径与引擎保持一致
            let running = d.clock_on || !crate::discipline::active_rules(c, &now, &d).is_empty();
            if !running {
                return Err("当前没有正在进行的自律时段，不需要解锁".into());
            }
        }
        let price = unlock_price(c) * minutes as i64;
        // 已经在解锁窗口里就拒绝：以前可以再买一次，钱照扣，
        // 而到期时间被改成"现在 + 新买的分钟数"—— 可能比原来还短
        //（15:00 买到 15:15，再买 5 分钟变成 15:07，白花 105 分）。
        let now_ts = chrono::Local::now().timestamp();
        if now_ts < c.points.unlock_until {
            let left = (c.points.unlock_until - now_ts) / 60 + 1;
            return Err(format!("这一轮已经解锁了（还剩约 {left} 分钟），等结束再买"));
        }
        if c.points.balance < price {
            return Err(format!(
                "积分不够：需要 {price} 分，你现在有 {} 分",
                c.points.balance
            ));
        }
        c.points.balance -= price;
        c.points.unlock_count_today += 1;
        c.points.unlock_until = now_ts + (minutes as i64) * 60;
        Ok((price, c.points.balance, c.points.unlock_until))
    })?;
    // 用积分买断 = 主动提前退出这一段：押的分没收（这是质押唯一的"惩罚"出口）。
    // 必须在写锁释放之后调用：stake_forfeit 自己会读配置，放进闭包里会自锁死。
    crate::focus::stake_forfeit(&shared);
    crate::guard::stop_guard();
    Ok(json!({
        "ok": true,
        "spent": spent,
        "balance": balance,
        "until": until,
    }))
}


/// 押一笔（默认 10 分）：跑完退本金，没被打断再加 20%
#[tauri::command]
pub fn stake_place(shared: State<'_, Arc<Shared>>, amount: Option<i64>) -> Result<Value, String> {
    let s = crate::focus::stake_place(&shared, amount.unwrap_or(crate::focus::STAKE))?;
    Ok(json!(s))
}


// ---------------- 首用向导 ----------------

/// 第三步：写时段 + 写规则（`apps` 是 exe 路径，空 = 这一步跳过）
#[tauri::command]
pub fn onboard_finish(
    shared: State<'_, Arc<Shared>>,
    days: Vec<u32>,
    from_hour: u32,
    to_hour: u32,
    apps: Vec<String>,
) -> Result<Value, String> {
    crate::onboard::apply(&shared, days, from_hour, to_hour, apps)
}


/// 现在就试 25 分钟（一次性方案，到点自动删掉并还原）
#[tauri::command]
pub fn onboard_try(shared: State<'_, Arc<Shared>>, minutes: Option<u32>) -> Result<Value, String> {
    crate::onboard::trial(&shared, minutes.unwrap_or(25))
}


/// 跳过向导（以后不再自动弹）
#[tauri::command]
pub fn onboard_skip(shared: State<'_, Arc<Shared>>) -> Result<(), String> {
    crate::onboard::set_done(&shared, true)
}


// ---------------- 周复盘 ----------------

/// 某一周的数据快照 + 已保存的回答（offset 0 = 本周，1 = 上周）
#[tauri::command]
pub fn review_week(offset: Option<i64>) -> Value {
    crate::review::week(offset.unwrap_or(1))
}


/// 保存五条回答（覆盖这一周）
#[tauri::command]
pub fn review_save(week: String, answers: Vec<String>) -> Result<(), String> {
    crate::review::save_answers(&week, answers)
}


/// 区间账本：报告/统计页的"本期被什么打断"
#[tauri::command]
pub fn ledger_range(start: String, end: String) -> Value {
    if !crate::distract::valid_day(&start) || !crate::distract::valid_day(&end) {
        return json!({ "error": "日期不合法", "items": [] });
    }
    let items = crate::ledger::range(&start, &end);
    let total: u32 = items.iter().map(|x| x.n).sum();
    json!({ "start": start, "end": end, "total": total, "items": items })
}


/// 今天的打断账本：谁打得最多
#[tauri::command]
pub fn ledger_today(limit: Option<usize>) -> Value {
    crate::ledger::top_today(limit.unwrap_or(6))
}


// ---------------- 段目标 / 打断计数 ----------------

/// 写（或清空）当前这一段的目标。不在时段里时明确报错，不静默失败——
/// 静默失败会让人以为"写了但没生效"，比不让写更糟。
#[tauri::command]
pub fn focus_goal_set(shared: State<'_, Arc<Shared>>, text: String) -> Result<Value, String> {
    let c = shared.config();
    let g = crate::focus::set_goal(&c, &text)?;
    // "今天目标做完了吗"会影响连续达标 → 立刻作废节奏缓存
    crate::rhythm::invalidate();
    Ok(json!(g))
}


/// 给某一段的目标打勾（done / partial / missed；空串 = 撤销）
///
/// 标成 done 会立刻发奖励分，返回里带 `bonus`，界面据此提示「目标完成 +5 分」。
#[tauri::command]
pub fn focus_goal_state(
    shared: State<'_, Arc<Shared>>,
    seg: i64,
    state: String,
) -> Result<Value, String> {
    let (g, bonus) = crate::focus::set_state(&shared, seg, &state)?;
    crate::rhythm::invalidate();
    Ok(json!({ "goal": g, "bonus": bonus }))
}


// ---------------- 分心事件 ----------------
//
// 一组很短的命令：加一条、看一天、勾一下、删一条。
// 之所以不合并成一个"万能"命令：HUD 上的快捷记录只调 `distract_add`，
// 它必须尽可能快（一次调用、一次落盘），不能为了复用去拼参数。

/// 记一条（HUD 按钮 → 输入框 → 回车）
#[tauri::command]
pub fn distract_add(shared: State<'_, Arc<Shared>>, text: String) -> Result<Value, String> {
    let c = shared.config();
    let item = crate::distract::add(&c, &text)?;
    let st = crate::distract::load();
    let pending = st.items.iter().filter(|x| !x.done).count();
    Ok(json!({ "item": item, "pending": pending }))
}


/// 某一天的全部事件（含按时段分组）+ 本月日历计数
#[tauri::command]
pub fn distract_day(day: Option<String>) -> Value {
    let d = day.filter(|x| !x.trim().is_empty()).unwrap_or_else(crate::distract::today);
    if !crate::distract::valid_day(&d) {
        return json!({ "error": "日期不合法", "day": d, "items": [], "groups": [] });
    }
    crate::distract::view_day(&d)
}


/// 某个月的日历计数（周视图不需要它，月视图才拉）
#[tauri::command]
pub fn distract_month(month: String) -> Value {
    let m = month.trim().to_string();
    // 只认 yyyy-MM：别让前端传个奇怪的串进来把日历画崩
    let ok = m.len() == 7
        && m.as_bytes()[4] == b'-'
        && m[..4].chars().all(|c| c.is_ascii_digit())
        && m[5..].chars().all(|c| c.is_ascii_digit());
    if !ok {
        return json!({ "error": "月份不合法", "days": {} });
    }
    crate::distract::view_month(&m)
}


#[tauri::command]
pub fn distract_toggle(id: String, done: bool) -> Result<Value, String> {
    let hit = crate::distract::set_done(&id, done)?;
    Ok(json!({ "ok": hit }))
}


#[tauri::command]
pub fn distract_delete(id: String) -> Result<Value, String> {
    let hit = crate::distract::delete(&id)?;
    Ok(json!({ "ok": hit }))
}


/// 一键清掉某天已完成的条目
#[tauri::command]
pub fn distract_clear_done(day: String) -> Result<Value, String> {
    if !crate::distract::valid_day(&day) {
        return Err("日期不合法".into());
    }
    let n = crate::distract::clear_done(&day)?;
    Ok(json!({ "cleared": n }))
}


/// 「自律时段一开始就盖上遮罩」——这是分心事件模块的前置条件：
/// 记录按钮在 HUD 上，HUD 只在专注期间出现；而遮罩是"这段属于你"的视觉边界。
/// 开关本身住在遮罩配置里（`mask.followSchedule`），这里只是给一个近路，
/// 免得用户为了这个勾选跑一趟「专注遮罩」页。
#[tauri::command]
pub fn distract_auto_mask(shared: State<'_, Arc<Shared>>, on: bool) -> Result<(), String> {
    shared.update_config(|c| {
        c.settings.mask.follow_schedule = on;
        Ok(())
    })?;
    // 立刻按新设置重算一次遮罩状态，不用等下一个轮询拍
    crate::mask::wake();
    Ok(())
}


/// 保存模块设置（间隔 / 上限天数 / 按钮位置 / 总开关）
#[tauri::command]
pub fn distract_save(
    shared: State<'_, Arc<Shared>>,
    enabled: bool,
    remind_minutes: i64,
    remind_max_days: i64,
    button_corner: String,
) -> Result<(), String> {
    // 间隔填 0 / 负数在界面上是"不重复提醒"，不是错误输入，所以这里不报错，只夹紧
    let d = crate::model::DistractCfg {
        enabled,
        button_corner,
        remind_minutes,
        remind_max_days,
    }
    .sanitized();
    shared.update_config(|c| {
        c.settings.distract = d;
        Ok(())
    })
}
