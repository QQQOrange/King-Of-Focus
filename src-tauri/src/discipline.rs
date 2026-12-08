//! 自律状态与「生效中的规则」——引擎和浏览器插件必须用同一份判定。
//!
//! 之前 monitor.rs（拦软件）和 server.rs（给插件的规则）各算各的：
//! monitor 认「自律时段接管」（时钟选中且 applyRules 打开 → 所有已启用规则立刻生效，
//! 忽略规则自己的时间表；休息段则整体暂停），server 却只看规则自己的时间表。
//! 于是出现一个要命的错位：
//!
//!   「自律时段开启 + 规则开启」时，主程序在拦软件，插件却一条规则都收不到，
//!   网站自律规则形同虚设（抖音照常能看）。
//!
//! 这里把判定收成一份，monitor 与 server 共用：
//! 插件拿到的规则 == 引擎此刻真正在执行的规则。

use crate::matcher;
use crate::model::{Config, Rule};
use crate::proc::WinApp;
use chrono::{Local, NaiveDateTime};

#[derive(Clone, Copy, Debug, Default)]
pub struct Discipline {
    /// 当前是否落在「自律时段」选中的小时里（含休息段）
    pub clock_in: bool,
    /// 是否处于该小时的休息段
    pub clock_break: bool,
    /// 是否处于专注段（真正在自律）—— **自律规则唯一的生效前提**
    pub clock_on: bool,
    /// 是否允许在自律时间内启用自律规则（设置里的总开关）
    pub apply_rules: bool,
    /// 休息段：整体暂停拦截
    pub hard_pause: bool,
    /// 是否有规则处于自己的番茄休息段
    pub on_break: bool,
    /// 当前是周几（0=周一）
    pub clock_weekday: u32,
    /// 当前小时（0–23），不在时段里时为 24
    pub clock_hour: u32,
    /// 当前阶段（专注/休息）剩余秒数
    pub clock_left: i64,
}

/// 一次性算出"现在处于自律的什么状态"
pub fn state(cfg: &Config, now: &NaiveDateTime) -> Discipline {
    let clock = crate::clock::state_at(cfg, *now);
    let clock_in = clock.map(|c| c.in_window).unwrap_or(false);
    let clock_break = clock.map(|c| c.in_break).unwrap_or(false);
    let apply = cfg.settings.focus_clock.apply_rules;
    Discipline {
        clock_in,
        clock_break,
        clock_on: clock.map(|c| c.focusing()).unwrap_or(false),
        apply_rules: apply,
        hard_pause: clock_break && apply,
        // 规则自带的番茄休息只有"这条规则真的会拦人"时才有意义。
        //
        // 引擎现在把自律规则当纯名单（不看 Rule.schedule），只在专注段且
        // apply_rules 打开时才生效。以前这里不看那两个前提，于是一条老配置里的
        // 规则番茄会在**什么都没拦**的时候把 HUD 拉起来、记一段自律、结束时弹恭喜。
        on_break: clock_break
            || (clock.map(|c| c.focusing()).unwrap_or(false)
                && apply
                && cfg.rules.iter().any(|l| {
                    l.enabled
                        && crate::sched::is_active(&l.schedule, now)
                        && crate::sched::is_break_now(&l.schedule, &l.brk, now)
                })),
        clock_weekday: clock.map(|c| c.weekday).unwrap_or(7),
        clock_hour: clock.map(|c| c.hour).unwrap_or(24),
        clock_left: clock.map(|c| c.left).unwrap_or(0),
    }
}

/// 这个进程被哪一条规则判为「不能开」——**拦截与休息结束收尾共用的唯一判定**。
///
/// 为什么抽出来：收尾（最小化 / 关闭）和拦截（强杀）必须是同一份口径，
/// 否则会出现"收尾把它收起来了，拦截却认为它不该拦"（或反过来）这种自相矛盾。
/// 语义与 monitor 里的拦截循环逐字一致：
///   · blacklist / both：apps 名单命中即拦（both 的名单部分在软件侧只按黑名单算，
///     白名单部分由插件在网页侧执行——这是历史行为，保持一致才不会出现两套结论）；
///   · whitelist：名单**外**的才拦，但系统保护进程 / 规则自定义保护进程放行。
pub fn blocked_rule<'a>(cfg: &Config, rules: &'a [Rule], app: &WinApp) -> Option<&'a Rule> {
    for l in rules {
        if l.mode == "whitelist" {
            let protected = matcher::is_protected(app, &cfg.settings.protected)
                || l.extra_protected
                    .iter()
                    .any(|p| p.eq_ignore_ascii_case(&app.name));
            if !protected && !matcher::rule_allows_app(l, app) {
                return Some(l);
            }
        } else if matcher::rule_blocks_app(l, app) {
            // 黑名单一侧以前完全没有保护：名单里写了 `*`、或标题规则过宽命中系统窗时，
            // 会直接把 explorer / dwm 这类进程结束掉。白名单有保护、黑名单没有，
            // 这个不对称本身就是 bug —— 拦"用户的应用"不该拦"系统的壳"。
            let protected = matcher::is_protected(app, &cfg.settings.protected)
                || l.extra_protected
                    .iter()
                    .any(|p| p.eq_ignore_ascii_case(&app.name));
            if !protected {
                return Some(l);
            }
        }
    }
    None
}

/// 当前生效中的自律规则：引擎拦软件、插件拦网页都用这一份
///
/// **自律规则没有自己的时间表。** 它的语义就一句话：
/// 「自律时间里不能打开的软件 / 网站」。
/// 什么时候算自律时间，完全由「自律时段」那一页决定；
/// 自律规则只管名单本身，不参与任何时间判定。
///
/// 所以这里只有三个条件：
///   1. 处于自律时间（`clock_on`，即自律时段的专注段）
///   2. 这条自律规则被启用
///   3. 它被**当前这套**自律时段绑定（没绑任何一条 = 全部生效）
///
/// 之前自律规则条目还带一张周时间表，那是把两件事混在了一起：
/// 用户想"9 点开始自律"，结果要去两个页面各排一次时间，很容易对不上。
/// 现在时间只在「自律时段」排一次，自律规则纯名单。
pub fn active_rules(cfg: &Config, now: &NaiveDateTime, d: &Discipline) -> Vec<Rule> {
    // 安全模式：连续几次启动都没撑住时，先别拦任何东西。
    //
    // 这里是所有拦截判定的唯一入口（拦软件 / 下发网页规则 / 自动打开 /
    // 遮罩是否绘制都读它），所以一行就够；放在各处分别判断迟早会漏一处，
    // 那正是"进了安全模式还在被关程序"的由来。
    if crate::boot::safe() {
        return Vec::new();
    }
    // 积分解锁窗口内：**所有拦截暂停**。
    // 界面承诺"到 xx 之前所有拦截暂停""解锁 N 分钟自由时间"，但以前只有
    // discipline::lock_info 读这个字段，于是花掉积分只换来"能退出、能改设置"，
    // 软件照拦、网页照拦、遮罩照盖 —— 用户花了分却什么都没得到。
    // 这里是拦截判定的唯一入口（monitor 拦软件、server 下发网页规则、
    // autoopen 自动打开、cmds 判断是否在自律），一处生效到处生效。
    let ts = now
        .and_local_timezone(chrono::Local)
        .single()
        .map(|x| x.timestamp())
        .unwrap_or_else(|| chrono::Local::now().timestamp());
    if ts < cfg.points.unlock_until {
        return Vec::new();
    }
    // 自律时间之外（含休息段、没选中的小时）→ 自律规则整体静默
    if !d.clock_on {
        return Vec::new();
    }
    // 总开关关掉 → 自律规则不随自律时间启用
    if !d.apply_rules {
        return Vec::new();
    }
    // 这套时段绑定的自律规则分组；空 = 不限制（老配置与默认行为）
    let fc = &cfg.settings.focus_clock;
    let bound: &[String] = fc
        .active_profile()
        .map(|p| p.bound.as_slice())
        .unwrap_or(&[]);
    cfg.rules
        .iter()
        .filter(|l| l.enabled)
        .filter(|l| bound.is_empty() || bound.contains(&l.id))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ClockCfg, HourPlan, Rule, Slot};

    fn base() -> Config {
        let mut c = Config::default();
        c.rules = vec![Rule {
            id: "r1".into(),
            name: "测试规则".into(),
            enabled: true,
            schedule: vec![vec![Slot { start: 0, end: 0 }]; 7], // 全天生效
            ..Rule::default()
        }];
        c
    }

    fn now_at(weekday: u32, hour: u32, minute: u32) -> NaiveDateTime {
        // 2026-10-26 是周一（weekday=0）
        let base = chrono::NaiveDate::from_ymd_opt(2026, 10, 26).unwrap();
        let day = base + chrono::Duration::days(weekday as i64);
        day.and_hms_opt(hour, minute, 0).unwrap()
    }

    fn clock_on(cfg: &mut Config, weekday: u32, hour: u32, work: u32, brk: u32) {
        let mut days = vec![vec![HourPlan::default(); 24]; 7];
        days[weekday as usize][hour as usize] = HourPlan { on: true, work, brk, from: 0, to: 60, seg: String::new(), wins: Vec::new() };
        cfg.settings.focus_clock = ClockCfg::with_days(true, days);
    }

    #[test]
    fn entry_schedule_is_ignored_now() {
        // 自律规则不再有自己的时间表：条目上的 schedule 写什么都不影响生效与否。
        // 时间只由「自律时段」决定 —— 这是本轮的核心语义变更。
        let mut c = base();
        // 故意写一个"现在肯定不在"的时间表（周一 3:00–4:00，现在是周三 10:30）
        c.rules[0].schedule = vec![vec![Slot { start: 180, end: 240 }]; 7];
        clock_on(&mut c, 2, 10, 60, 0);
        let now = now_at(2, 10, 30);
        let d = state(&c, &now);
        assert!(d.clock_on);
        assert_eq!(
            active_rules(&c, &now, &d).len(),
            1,
            "自律时间内、条目已启用 → 生效，条目自己的时间表不再参与判定"
        );
    }

    #[test]
    fn blacklist_active_inside_discipline_time_with_empty_schedule() {
        let mut c = base();
        clock_on(&mut c, 2, 10, 60, 0);
        let now = now_at(2, 10, 30);
        let d = state(&c, &now);
        assert!(d.clock_on);
        assert_eq!(active_rules(&c, &now, &d).len(), 1, "自律时间内应生效");
    }

    /// 黑名单一侧也要保护系统进程：名单里写 `*` 时不能把 explorer 结束掉。
    /// 以前只有白名单分支判断 is_protected，黑名单是"名单命中就拦"。
    /// 积分解锁窗口内所有拦截暂停（界面承诺"到 xx 之前所有拦截暂停"）。
    /// 以前只有 discipline::lock_info 读 unlock_until，花积分换不到任何东西。
    #[test]
    fn points_unlock_pauses_all_rules() {
        let mut c = base();
        clock_on(&mut c, 2, 10, 60, 0);
        let now = now_at(2, 10, 5);
        let d = state(&c, &now);
        assert_eq!(active_rules(&c, &now, &d).len(), 1, "前提：此刻规则生效");
        let ts = now
            .and_local_timezone(chrono::Local)
            .single()
            .expect("本地时间可解析")
            .timestamp();
        c.points.unlock_until = ts + 600;
        assert!(
            active_rules(&c, &now, &d).is_empty(),
            "解锁期间不该有任何规则生效"
        );
    }

    #[test]
    fn blacklist_skips_protected_process() {
        let mut c = base();
        clock_on(&mut c, 2, 10, 60, 0);
        c.rules[0].apps = vec![crate::model::AppEntry {
            kind: "name".into(),
            value: "*".into(),
            ..Default::default()
        }];
        let now = now_at(2, 10, 5);
        let d = state(&c, &now);
        assert!(d.clock_on, "前提：10:00 的专注段里");
        let rules = active_rules(&c, &now, &d);
        assert_eq!(rules.len(), 1, "前提：这条规则此刻生效");
        let sys = crate::proc::WinApp {
            pid: 4,
            hwnd: 0,
            path: r"C:\Windows\explorer.exe".into(),
            name: "explorer".into(),
            title: "桌面".into(),
        };
        assert!(blocked_rule(&c, &rules, &sys).is_none(), "系统进程必须放过");
        let user_app = crate::proc::WinApp {
            pid: 5,
            hwnd: 0,
            path: r"D:\Games\steam.exe".into(),
            name: "steam".into(),
            title: "Steam".into(),
        };
        assert!(blocked_rule(&c, &rules, &user_app).is_some(), "普通应用照常拦");
    }

    #[test]
    fn clock_break_pauses_everything() {
        let mut c = base();
        clock_on(&mut c, 2, 10, 40, 20);
        let now = now_at(2, 10, 45); // 40 分专注已过 → 休息段
        let d = state(&c, &now);
        assert!(d.clock_break);
        assert!(d.hard_pause);
        assert!(!d.clock_on, "休息段不算自律时间");
        assert!(active_rules(&c, &now, &d).is_empty(), "休息段应整体放行");
    }

    #[test]
    fn apply_rules_off_means_clock_does_not_force_rules() {
        let mut c = base();
        clock_on(&mut c, 2, 10, 60, 0);
        c.settings.focus_clock.apply_rules = false;
        let now = now_at(2, 10, 30);
        let d = state(&c, &now);
        assert!(d.clock_on, "时钟本身仍在专注段");
        assert!(active_rules(&c, &now, &d).is_empty(), "总开关关掉后自律规则不启用");
    }

    #[test]
    fn disabled_entry_never_active() {
        let mut c = base();
        c.rules[0].enabled = false;
        clock_on(&mut c, 2, 10, 60, 0);
        let now = now_at(2, 10, 30);
        let d = state(&c, &now);
        assert!(active_rules(&c, &now, &d).is_empty());
    }

    /// 两套方案绑定不同的自律规则分组：同一时刻按"当前那套"的绑定判定。
    ///
    /// 这是"每套自律时段可自定义绑定某一套自律规则中的分组"的核心验收：
    /// 切方案不只是换时间表，还要换"这段时间管哪些名单"。
    #[test]
    fn profile_binding_selects_which_lists_apply() {
        let mut c = base();
        c.rules.push(Rule {
            id: "r2".into(),
            name: "娱乐".into(),
            enabled: true,
            ..Rule::default()
        });
        clock_on(&mut c, 2, 10, 60, 0);
        // 第二套方案（同一天同一小时），只绑 "r2"
        let mut p2 = c.settings.focus_clock.profiles[0].clone();
        p2.id = "p2".into();
        p2.name = "周末".into();
        p2.bound = vec!["r2".into()];
        c.settings.focus_clock.profiles.push(p2);

        let now = now_at(2, 10, 30);

        // 用第一套（bound 为空 = 全部）→ 两条都生效
        c.settings.focus_clock.active = "p1".into();
        let d = state(&c, &now);
        let ids: Vec<String> = active_rules(&c, &now, &d).into_iter().map(|l| l.id).collect();
        assert_eq!(ids.len(), 2, "未绑定 = 全部生效：{ids:?}");

        // 切到第二套（只绑 r2）→ 只剩 r2
        c.settings.focus_clock.active = "p2".into();
        let d = state(&c, &now);
        let ids: Vec<String> = active_rules(&c, &now, &d).into_iter().map(|l| l.id).collect();
        assert_eq!(ids, vec!["r2".to_string()], "绑定后只应生效被绑的那条：{ids:?}");
    }

    /// 绑定到一条"没启用"的自律规则 → 不生效（enabled 仍然是硬门槛）
    #[test]
    fn binding_cannot_force_disabled_list() {
        let mut c = base();
        clock_on(&mut c, 2, 10, 60, 0);
        c.settings.focus_clock.profiles[0].bound = vec!["r1".into()];
        c.rules[0].enabled = false;
        let now = now_at(2, 10, 30);
        let d = state(&c, &now);
        assert!(active_rules(&c, &now, &d).is_empty(), "绑定不能绕过 enabled 开关");
    }

    /// 与时间无关的回归：休息段即使绑定了也不生效
    #[test]
    fn binding_still_respects_break_pause() {
        let mut c = base();
        clock_on(&mut c, 2, 10, 40, 20);
        c.settings.focus_clock.profiles[0].bound = vec!["r1".into()];
        let now = now_at(2, 10, 45);
        let d = state(&c, &now);
        assert!(d.clock_break);
        assert!(active_rules(&c, &now, &d).is_empty());
    }
}

// ---- 固化锁定的判定（原在 guard.rs） ----
//
// 这些函数只做"现在该不该锁 / 这次改动算不算削弱纪律"的判断，
// 纯 `&Config` 进、`bool`/`Option<String>` 出，不碰进程也不写文件。
// 它们原先和"杀进程、拉守护进程"混在 guard.rs 里，结果是
// onboard（问一句能不能改）和 sleep（问一句能不能退）都要反向依赖整个 guard，
// 三个模块围成一个环。判定属于纪律，执行才属于 guard。


#[derive(Clone, Debug, Default)]
pub struct LockInfo {
    pub locked: bool,
    /// 触发锁定的规则名
    pub names: Vec<String>,
    /// 本轮锁定结束时间戳（时段结束）
    pub until: i64,
    /// 界面上显示的 "21:30"
    pub until_text: String,
    /// 积分解锁到什么时候
    pub unlocked_until: i64,
}



/// 与 `lock_info` 相同，但"现在"可以指定（便于测试）。
pub fn lock_info_at(cfg: &Config, nd: chrono::NaiveDateTime) -> LockInfo {
    // 测试模式：自律开关随时可用，不做任何固化锁定
    if crate::testmode::on() {
        return LockInfo::default();
    }
    let ts = nd.and_local_timezone(Local).single().map(|x| x.timestamp()).unwrap_or_else(|| Local::now().timestamp());

    // 用积分解锁期间：一律不锁
    if ts < cfg.points.unlock_until {
        let d = chrono::DateTime::from_timestamp(cfg.points.unlock_until, 0)
            .map(|x| x.with_timezone(&Local))
            .map(|x| x.format("%H:%M:%S").to_string())
            .unwrap_or_default();
        return LockInfo {
            locked: false,
            names: vec![],
            until: 0,
            until_text: d.clone(),
            unlocked_until: cfg.points.unlock_until,
        };
    }

    let mut names = Vec::new();
    let mut until = 0i64;
    // 固化（硬锁）是自律规则条目的属性，因此同样**只在自律时间生效**：
    // 自律时段之外用户是自由的，这时候还锁着退出/设置，只会让人觉得
    // 软件在乱管闲事。门槛用 clock_on（专注段），休息段不锁。
    let d = crate::discipline::state(cfg, &nd);
    if !d.clock_on {
        return LockInfo::default();
    }
    // 没打开「时段内让已启用的自律规则立即生效」时，一条规则都不拦
    // （discipline::active_rules 会直接返回空）。这时候还把人锁死、
    // 还不许退出，等于"什么都没拦，但不许走"—— 和 README 的描述正好相反。
    if !d.apply_rules {
        return LockInfo::default();
    }
    // 这套自律时段绑定了哪些规则；空 = 不限制（与 discipline::active_rules 同一口径）。
    // 不看绑定的话，用户把「周末」方案只绑「娱乐」组，工作组里的固化规则照样把他锁住，
    // 而且 lock_names 显示的还是一条此刻并不生效的规则名。
    let bound: Vec<String> = cfg
        .settings
        .focus_clock
        .active_profile()
        .map(|p| p.bound.clone())
        .unwrap_or_default();
    for l in cfg.rules.iter() {
        if !l.enabled || !l.hard {
            continue;
        }
        if !bound.is_empty() && !bound.contains(&l.id) {
            continue;
        }
        // 不再看 `l.schedule`（条目自己的周时间表）。
        //
        // 引擎那边（discipline::active_rules）早就把自律规则当"纯名单"了：
        // 什么时候算自律时间，只由「自律时段」决定。这里如果还按旧的时间表收窄，
        // 就会出现"规则在拦人，但固化没生效"（画了格子的老规则在格子外仍拦，
        // 却不锁退出）或者反过来 —— 两个口径必须由同一个函数说了算。
        //
        // 安全闸：没有明确结束时间的条目不参与固化，
        // 用自律时段本身的下一次翻转兜底，保证一定有一个"自然解封"的时刻。
        let left = crate::clock::seconds_until_change(cfg).unwrap_or_else(|| d.clock_left.max(0));
        if left <= 0 {
            continue;
        }
        names.push(l.name.clone());
        until = until.max(ts + left);
    }
    let until_text = chrono::DateTime::from_timestamp(until, 0)
        .map(|x| x.with_timezone(&Local))
        .map(|x| x.format("%H:%M").to_string())
        .unwrap_or_default();
    LockInfo {
        locked: !names.is_empty(),
        names,
        until,
        until_text,
        unlocked_until: 0,
    }
}


pub fn lock_info(cfg: &Config) -> LockInfo {
    lock_info_at(cfg, Local::now().naive_local())
}


pub fn is_locked(shared: &crate::shared::Shared) -> bool {
    lock_info(&shared.config()).locked
}



/// 与 `discipline_violation` 相同，但"现在"可以指定（便于测试）。
pub fn discipline_violation_at(
    old: &Config,
    new: &Config,
    now: chrono::NaiveDateTime,
) -> Option<String> {
    let d = crate::discipline::state(old, &now);
    if !d.clock_in {
        return None; // 不在自律时段内 → 随便改
    }

    let oc = &old.settings.focus_clock;
    let nc = &new.settings.focus_clock;

    // 1) 总开关两个方向都不能动（时段内它只能保持"开"）
    if oc.enabled != nc.enabled {
        return Some(if nc.enabled {
            "自律时段生效中，总开关已锁定，等这一段结束再改".into()
        } else {
            "自律时段生效中，不能关闭「自律时段」总开关".into()
        });
    }
    // 2) "时段内让规则立即生效"不能关
    if oc.apply_rules && !nc.apply_rules {
        return Some("自律时段生效中，不能关闭「时段内让已启用的自律规则立即生效」".into());
    }
    // 2.5) 「自律时段内允许退出」是单向的：时段内只能往"更严"改。
    //      关掉它可以（那是在加强纪律），但时段内不能再打开——
    //      否则这一整条"退出禁令"就成了摆设：点一下开关就绕过去了。
    if !old.settings.allow_quit_in_session && new.settings.allow_quit_in_session {
        return Some("自律时段生效中，不能重新打开「自律时段内允许退出」".into());
    }
    // 2.6) 几个"一键关掉全部拦截"的总闸：时段内只能往更严的方向改。
    //
    //   这几项以前完全不在检查范围里 —— 于是自律时段内点一下「演练模式」，
    //   软件/网页/浏览器三处拦截全部变成"只记录不关闭"；往「全局保护名单」
    //   里加一个进程名，它就再也不被拦。界面还会提示"已保存"。
    if !old.settings.dry_run && new.settings.dry_run {
        return Some("自律时段生效中，不能打开「演练模式」（它会让所有拦截只记录不关闭）".into());
    }
    if old.settings.guard_browser && !new.settings.guard_browser {
        return Some("自律时段生效中，不能关闭「浏览器守护」".into());
    }
    if old.settings.block_taskmgr && !new.settings.block_taskmgr {
        return Some("自律时段生效中，不能关闭「禁止打开任务管理器」".into());
    }
    if old.settings.site_close_browser && !new.settings.site_close_browser {
        return Some("自律时段生效中，不能关闭「网页被拦时关闭整个浏览器」".into());
    }
    if old.settings.soft_close && !new.settings.soft_close {
        return Some("自律时段生效中，不能关闭「先温和关闭」".into());
    }
    // 保护名单只允许"减"不允许"增"：多一个被保护的进程 = 多一条漏网的路。
    for p in new.settings.protected.iter() {
        let lp = p.trim().to_lowercase();
        if lp.is_empty() {
            continue;
        }
        if !old
            .settings
            .protected
            .iter()
            .any(|x| x.trim().to_lowercase() == lp)
        {
            return Some(format!("自律时段生效中，不能把「{p}」加进全局保护名单"));
        }
    }
    // 3) 正在生效的那套方案不能被切走 / 删掉
    let old_id = oc.active_profile().map(|p| p.id.clone()).unwrap_or_default();
    let new_id = nc.active_profile().map(|p| p.id.clone()).unwrap_or_default();
    if old_id != new_id {
        return Some("自律时段生效中，不能切换「星期时段」方案".into());
    }
    let (Some(od), Some(nd)) = (oc.active_days(), nc.active_days()) else {
        return Some("自律时段生效中，不能删除正在生效的「星期时段」方案".into());
    };
    // 4) 已选中的时段不能取消
    for (d_i, day) in od.iter().enumerate() {
        for (h_i, p) in day.iter().enumerate() {
            if !p.on {
                continue;
            }
            let still_on = nd
                .get(d_i)
                .and_then(|d2| d2.get(h_i))
                .map(|p2| p2.on)
                .unwrap_or(false);
            if !still_on {
                return Some(format!(
                    "自律时段生效中，不能取消已选中的时段（{} {}:00）",
                    crate::clock::WEEKDAY_NAMES.get(d_i).copied().unwrap_or("?"),
                    h_i
                ));
            }
        }
    }
    // 5) 正在生效的这一小时，专注 / 休息时长不能改（否则等于用"改时长"逃逸）
    if d.clock_weekday < 7 && d.clock_hour < 24 {
        let op = od.get(d.clock_weekday as usize).and_then(|x| x.get(d.clock_hour as usize));
        let np = nd.get(d.clock_weekday as usize).and_then(|x| x.get(d.clock_hour as usize));
        if let (Some(op), Some(np)) = (op, np) {
            if (op.work, op.brk) != (np.work, np.brk) {
                return Some(format!(
                    "自律时段生效中，不能改这一小时（{} {}:00）的专注 / 休息时长",
                    crate::clock::WEEKDAY_NAMES.get(d.clock_weekday as usize).copied().unwrap_or("?"),
                    d.clock_hour
                ));
            }
        }
    }
    // 5.5) 这一段的"结束时刻"不能提前。
    //
    //    上面只比较了当前这一小时的 on/work/brk，而界面上的格子菜单是按**单个小时**
    //    改的：把正在进行的那一段的最后一格 to 改小（当前小时完全没变），
    //    clock::state_at 到点就返回 None —— 一段 09:00-12:00 的自律在 11:01 就结束了。
    //    这里直接比"这一段什么时候完"，把"换个方式提前结束"堵掉。
    let old_end = crate::sched::segment_bounds(old, now).map(|(_, e, _)| e);
    let new_end = crate::sched::segment_bounds(new, now).map(|(_, e, _)| e);
    if new_end < old_end {
        return Some("自律时段生效中，不能提前结束正在进行的那一段".into());
    }
    // 6) 规则的启用开关：时段内一律锁死（开、关都不行）
    for l in &old.rules {
        match new.rules.iter().find(|x| x.id == l.id) {
            None => {
                if l.enabled {
                    return Some(format!("自律时段生效中，不能删除自律规则「{}」", l.name));
                }
            }
            Some(nl) if nl.enabled != l.enabled => {
                return Some(if l.enabled {
                    format!("自律时段生效中，不能关闭自律规则「{}」", l.name)
                } else {
                    format!("自律时段生效中，自律规则开关已锁定，不能开启自律规则「{}」", l.name)
                });
            }
            _ => {}
        }
    }
    // 6) 名单内容也不能偷偷删：删掉一条自律规则 = 放行一个软件 / 一个网站，
    //    再加一条"网站例外" = 同样放行。只挡删，不挡加（加条目是加强纪律）。
    for l in &old.rules {
        if !l.enabled {
            continue;
        }
        let Some(nl) = new.rules.iter().find(|x| x.id == l.id) else {
            continue; // 整条规则被删，上面第 5 条已经拦过
        };
        for a in &l.apps {
            if !nl.apps.iter().any(|x| x.id == a.id) {
                let name = if a.label.is_empty() { &a.value } else { &a.label };
                return Some(format!(
                    "自律时段生效中，不能从自律规则「{}」里删掉软件「{}」",
                    l.name, name
                ));
            }
        }
        for s in &l.sites {
            if !nl.sites.iter().any(|x| x.id == s.id) {
                let name = if s.label.is_empty() { &s.pattern } else { &s.label };
                return Some(format!(
                    "自律时段生效中，不能从自律规则「{}」里删掉网站「{}」",
                    l.name, name
                ));
            }
        }
        for e in &nl.exceptions {
            if !l.exceptions.iter().any(|x| x.eq_ignore_ascii_case(e)) {
                return Some(format!(
                    "自律时段生效中，不能给自律规则「{}」新增网站例外「{}」",
                    l.name, e
                ));
            }
        }
        // 6) 条目内容被"换掉"：只比 id 是不够的。
        //
        //    以前只检查"有没有被删"，于是把一条已存在的软件条目的 value 从
        //    steam.exe 改成 notepad.exe（id 不变），拦截目标就被悄悄换走了。
        for a in &l.apps {
            if let Some(na) = nl.apps.iter().find(|x| x.id == a.id) {
                if na.value != a.value {
                    return Some(format!(
                        "自律时段生效中，不能改自律规则「{}」里软件的拦截目标",
                        l.name
                    ));
                }
            }
        }
        for s in &l.sites {
            if let Some(ns) = nl.sites.iter().find(|x| x.id == s.id) {
                if ns.pattern != s.pattern {
                    return Some(format!(
                        "自律时段生效中，不能改自律规则「{}」里网站的匹配内容",
                        l.name
                    ));
                }
            }
        }
        // 7) 固化不能关、生效类型不能放松
        if l.hard && !nl.hard {
            return Some(format!("自律时段生效中，不能关闭自律规则「{}」的固化", l.name));
        }
        if l.mode == "whitelist" && nl.mode != "whitelist" {
            return Some(format!(
                "自律时段生效中，不能把自律规则「{}」从「只允许」改成「只拦截」",
                l.name
            ));
        }
    }
    // 8) 浏览器巡检是另一道闸（和 guard_browser 不是一个开关）
    if old.settings.browser_guard.enabled && !new.settings.browser_guard.enabled {
        return Some("自律时段生效中，不能关闭「浏览器巡检」".into());
    }
    // 9) 当前这一小时的休息上限：调大等于把专注段切碎
    if let (Some(op), Some(np)) = (oc.active_profile(), nc.active_profile()) {
        if op.def_cap != np.def_cap {
            return Some("自律时段生效中，不能改这一小时的休息上限".into());
        }
    }
    None
}



/// 自律时段内：拒绝"削弱纪律"的设置改动。
///
/// 只拦真正会让**当前这段自律**失效的改动：
///   · 关掉 / 打开「自律时段」总开关（时段内两个方向都锁死）
///   · 关掉「时段内让已启用规则立即生效」
///   · 切换 / 删除正在生效的那套「星期时段」方案
///   · 取消已经选中的时段（含"清空全部"）
///   · 改掉正在生效的这一小时的专注 / 休息时长（防止"改时长"逃逸）
///   · 动任何一条规则的启用开关（开、关都不行）、删掉已启用的规则
///
/// 门槛用 `clock_in`（含休息段）而不是 `clock_on`：
/// 一个 50/10 的小时段里每分钟都在开关状态之间跳，
/// 只在专注段锁定等于"每小时给你 10 分钟随便改"。
///
/// 其它设置（外观、统计、提醒……）照常可改——固化锁定之外不该把软件变成石头。
/// 测试模式下随时可调（测试模式的意义本来就是"随时开关"）。
pub fn discipline_violation(old: &Config, new: &Config) -> Option<String> {
    if crate::testmode::on() {
        return None;
    }
    discipline_violation_at(old, new, crate::sched::now_local())
}



/// 整份配置被"外部来源"覆盖时的守卫（备份恢复 / 云同步下载）。
///
/// 这两个入口以前是直接 `cfg::save`，完全绕过 `save_config` 的校验：
/// 自律时段里恢复一份「规则已关闭」的旧备份、或者自动同步拉到别的设备上
/// 那份还没开规则的配置，等于一键绕过纪律。现在统一走这里判断。
pub fn config_replace_blocked(old: &Config, new: &Config) -> Option<String> {
    if crate::testmode::on() {
        return None;
    }
    let info = lock_info(old);
    if info.locked {
        return Some(format!(
            "自律固化中（{} 结束），现在不能整份覆盖配置",
            if info.until_text.is_empty() { "本时段".to_string() } else { info.until_text }
        ));
    }
    discipline_violation(old, new)
}



/// 与 `exit_blocked` 相同，但"现在"可以指定（便于测试）。
///
/// 返回值是**直接给用户看的**（通知卡正文、托盘提示），所以必须跟着界面语言走。
/// `Config` 里就带着 `settings.lang`，不需要额外的 AppHandle 参数。
pub fn exit_blocked_at(cfg: &Config, now: chrono::NaiveDateTime) -> Option<String> {
    let en = cfg.settings.lang == "en";
    // 睡眠时段：锁定期间不许退出（否则把程序一关就等于绕过了整条链路）。
    // 用纯配置判定，不依赖进程内的倒计时状态。
    let ts = now.and_local_timezone(Local).single().map(|x| x.timestamp())
        .unwrap_or_else(|| Local::now().timestamp());
    if crate::sleep::locked_by_cfg(cfg, ts) {
        return Some(if en {
            "Sleep-time lock is on: unlock with points, or wait until this window ends.".into()
        } else {
            "睡眠时段锁定中：只能用积分解锁，或者等这一段结束".into()
        });
    }
    // 积分解锁窗口内一切暂停 —— 包括"不许退出"。
    // README 写的是"所有拦截暂停、可以退出程序、守护进程退出"，
    // 而以前只有 lock_info 读这个字段，于是花掉积分仍然退不出去。
    if ts < cfg.points.unlock_until {
        return None;
    }
    // 注意用带 `now` 的那个版本：早期这里读的是真实时钟，
    // 导致"可注入时间"的函数在测试里行为随运行时刻变化。
    let info = lock_info_at(cfg, now);
    if info.locked {
        let until = if info.until_text.is_empty() {
            if en { "this session".to_string() } else { "本时段".to_string() }
        } else {
            info.until_text
        };
        return Some(if en {
            format!("Discipline is locked in (ends at {until}) — the app cannot quit right now.")
        } else {
            format!("自律固化中（{until} 结束），现在不能退出程序")
        });
    }
    let d = crate::discipline::state(cfg, &now);
    if d.clock_in {
        // 设置里允许在自律时段内退出 → 不再拦关窗口
        if cfg.settings.allow_quit_in_session {
            return None;
        }
        let mins = (d.clock_left / 60).max(1);
        return Some(if en {
            format!("Quitting is disabled during a discipline session (about {mins} min left).")
        } else {
            format!("自律时段内已禁止退出（约 {mins} 分钟后结束）")
        });
    }
    None
}



/// 现在能不能退出程序。
///
/// 两种情况不允许退出：
///   · 固化锁定中（硬锁，规则的"固化"开关打开时）
///   · 自律时段正在专注（休息段不算——休息本来就不是自律时间）
pub fn exit_blocked(cfg: &Config) -> Option<String> {
    if crate::testmode::on() {
        return None;
    }
    exit_blocked_at(cfg, crate::sched::now_local())
}
