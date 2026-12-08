//! 自律固化（硬核锁定）：锁定判定、守护进程互保、任务管理器封杀
//!
//! 锁定期间：
//!   · 不能退出程序（托盘 / 命令都会被拒绝）
//!   · 不能修改任何设置（save_config 直接报错）
//!   · 任务管理器 / Process Hacker / 注册表编辑器 等工具会被立刻关闭
//!   · 主进程被杀掉时，`--guard` 守护进程会在 2 秒内把它拉起来
//!
//! 解除只有两条路：时段自然结束，或者用积分解锁。

use crate::cfg;
// 守护进程每 2 秒问一次"现在还该不该锁"——判定在 discipline，执行在本模块。
use crate::discipline::lock_info;
use crate::model::Config;
use crate::proc;
use chrono::Local;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::thread;
use std::time::Duration;

pub const BANNED_PROCS: [&str; 9] = [
    "taskmgr",
    "procexp",
    "procexp64",
    "processhacker",
    "systeminformer",
    "msconfig",
    "regedit",
    "autoruns",
    "autorunsc",
];

pub use crate::proc::CREATE_NO_WINDOW;
const DETACHED_PROCESS: u32 = 0x0000_0008;












/// 自律时段内是否被"禁止退出"锁住。
///
/// 条件只有两个：设置里关掉了「自律时段内允许退出」，且现在落在生效时段里。
///
/// 判定用 `clock_in`（整个生效时段，含休息段）而不是 `clock_on`（专注段）：
/// 用户在设置里读到的文案是"自律时间内能不能退出"，休息那几分钟同样属于
/// 这段时间，不能因为"正好在休息"就允许退出——那等于留了个后门。
///
/// 固化（`lock_info`）是另一套机制，不在这里管：固化期间本来就另有守卫，
/// 而强制退出正是用户从固化里出来的通道，这条通道不能被这个开关一起关掉。
pub fn session_quit_locked(cfg: &Config) -> bool {
    if crate::testmode::on() {
        return false;
    }
    // 积分解锁期间可以退出（和"所有拦截暂停"同一口径）
    if crate::sched::now_local()
        .and_local_timezone(Local)
        .single()
        .map(|x| x.timestamp())
        .unwrap_or(0)
        < cfg.points.unlock_until
    {
        return false;
    }
    if cfg.settings.allow_quit_in_session {
        return false;
    }
    crate::discipline::state(cfg, &crate::sched::now_local()).clock_in
}

/// 被「禁止退出」挡住时给用户看的说明；没被挡住返回 None
pub fn session_quit_hint(cfg: &Config) -> Option<String> {
    let en = cfg.settings.lang == "en";
    // 睡眠时段优先：锁定期内连"强制退出"也走这条闸（不然 Ctrl+Alt+F4 一按，
    // 程序没了，关机也就没了 —— 整套限制形同虚设）
    if crate::sleep::locked_by_cfg(cfg, Local::now().timestamp()) {
        return Some(if en {
            "Sleep-time lock is on: unlock with points, or wait until this window ends.".into()
        } else {
            "睡眠时段锁定中：只能用积分解锁，或者等这一段结束".into()
        });
    }
    if !session_quit_locked(cfg) {
        return None;
    }
    let d = crate::discipline::state(cfg, &crate::sched::now_local());
    let mins = (d.clock_left / 60).max(1);
    Some(if en {
        format!(
            "A discipline session is running (about {mins} min left) and \"Allow quitting during sessions\" is off."
        )
    } else {
        format!(
            "自律时段正在生效（约 {mins} 分钟后结束），设置里关掉了「自律时段内允许退出」，现在无法退出"
        )
    })
}

// ---------------- 守护进程 ----------------

fn hb_path() -> PathBuf {
    cfg::data_dir().join("guard.hb")
}

fn pid_path() -> PathBuf {
    cfg::data_dir().join("guard.pid")
}

pub fn write_heartbeat() {
    let ts = Local::now().timestamp().to_string();
    let _ = std::fs::write(hb_path(), ts);
}

fn heartbeat_age() -> i64 {
    match std::fs::read_to_string(hb_path()) {
        Ok(s) => match s.trim().parse::<i64>() {
            Ok(t) => Local::now().timestamp() - t,
            Err(_) => 9999,
        },
        Err(_) => 9999,
    }
}

/// 解析 `guard.pid`：新格式 `"pid 创建时间"`，老格式只有 `"pid"`（创建时间记 0）。
fn parse_pid_file(s: &str) -> Option<(u32, i64)> {
    let mut it = s.split_whitespace();
    let pid: u32 = it.next()?.trim().parse().ok()?;
    let created: i64 = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
    Some((pid, created))
}

fn existing_guard() -> Option<u32> {
    let s = std::fs::read_to_string(pid_path()).ok()?;
    let (pid, want) = parse_pid_file(&s)?;
    if !proc::is_alive(pid) {
        return None;
    }
    // 新格式连创建时间一起写。PID 被复用给别的进程时创建时间对不上，
    // 这里必须判定为"守护已经不在"：否则 (a) 真正需要的守护不会被拉起、
    // (b) 退出时 stop_guard 会把那个无辜进程杀掉。
    // 老格式只有 pid（升级当次可能残留），按 pid 认。
    if want != 0 {
        let got = proc::creation_time(pid).unwrap_or(0);
        if got != want {
            return None;
        }
    }
    Some(pid)
}

/// 守护进程是否还活着（pid 文件在、进程在、且创建时间对得上）
pub fn guard_alive() -> bool {
    existing_guard().is_some()
}

/// 守护进程用的可执行文件路径。
///
/// 为什么不用 current_exe：守护和主程序共用同一个映像名时，一句
/// `taskkill /F /IM "King Of Focus.exe"` 就能把两个一起杀掉，整套"杀不掉"就没了。
/// 所以把主程序复制一份到数据目录、改名成 `kof-guard.exe` 再启动 —— 映像名不同，
/// taskkill 只能杀掉其中一个。主程序升级后（大小/时间变了）自动刷新这份副本。
fn guard_exe() -> Option<PathBuf> {
    let src = std::env::current_exe().ok()?;
    let dst = cfg::data_dir().join(GUARD_EXE);
    let need = match (std::fs::metadata(&src), std::fs::metadata(&dst)) {
        (Ok(a), Ok(b)) => a.len() != b.len() || a.modified().ok() != b.modified().ok(),
        (Ok(_), Err(_)) => true,
        _ => false,
    };
    if need {
        // 先写临时名再改名：守护进程可能正在跑，直接覆盖会失败
        let tmp = cfg::unique_tmp(&dst);
        if std::fs::copy(&src, &tmp).is_ok() {
            if std::fs::rename(&tmp, &dst).is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
        }
    }
    if dst.exists() {
        Some(dst)
    } else {
        // 复制不出来（权限/杀软）就退回原样：宁可共用映像名，也不能没有守护
        Some(src)
    }
}

/// 守护进程要复活的主程序路径（由 `--main-exe` 传入）
static MAIN_EXE: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

const GUARD_EXE: &str = "kof-guard.exe";

/// 上次拉起守护的时刻。用来防"两次检查间隔小于子进程写出 pid 的时间"时拉起两份：
/// `existing_guard()` 只看 pid 文件，而子进程要过一会儿才写。
static LAST_SPAWN: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// 确保守护进程在跑（只在锁定时调用）
pub fn ensure_guard() {
    if existing_guard().is_some() {
        return;
    }
    // 5 秒内只拉一次：守护写 pid 文件之前，第二个调用者也会看到"没有守护"。
    // 两份守护会互相覆盖 pid、各跑一套"复活"逻辑，退出时只杀得掉其中一个。
    if let Ok(mut g) = LAST_SPAWN.lock() {
        if let Some(t) = *g {
            if t.elapsed().as_secs() < 5 {
                return;
            }
        }
        *g = Some(std::time::Instant::now());
    }
    let Some(exe) = guard_exe() else {
        return;
    };
    let main = std::env::current_exe().unwrap_or_default();
    let _ = Command::new(exe)
        .arg("--guard")
        .arg("--main-exe")
        .arg(main)
        .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
        .spawn();
}

/// 守护进程主体（由 main 在 `--guard` 参数时调用）
pub fn guard_main() {
    // 已经有别的守护在跑就退出，避免越滚越多
    if let Some(p) = existing_guard() {
        if p != std::process::id() {
            return;
        }
    }
    let own = std::process::id();
    let created = proc::creation_time(own).unwrap_or(0);
    let _ = std::fs::write(pid_path(), format!("{own} {created}"));

    // 复活节流：**永远不放弃**，只是越频繁越慢。
    //
    // 以前这里是"复活满 40 次就 break"。一轮约 6 秒（2 秒轮询 + 4 秒等心跳），
    // 也就是 4 分钟出头，用任务管理器反复结束主进程 40 次，守护就会自己退出
    // 并删掉 pid/心跳文件 —— 此后这一整个固化时段再没有任何东西拦着用户，
    // 而且界面上不会有任何提示。防"崩溃循环"的初心没错，但代价是留下了一条
    // 成本已知、可以写成 .bat 循环的逃逸路径。
    //
    // 现在改成退避：strikes 只用来拉长间隔，不设退出阈值。
    // 真要处理"装坏了起不来"的情况，也不该靠放弃保护来解决。
    let mut strikes = 0u32;
    loop {
        thread::sleep(Duration::from_secs(2));
        // 主进程主动退出（强制退出）→ 不复活
        if quit_requested() {
            let _ = std::fs::remove_file(pid_path());
            let _ = std::fs::remove_file(hb_path());
            return;
        }
        let info = lock_info(&cfg::load());
        if !info.locked {
            break; // 时段结束 / 积分解锁 → 守护自己退出
        }
        if heartbeat_age() > 8 {
            if respawn_main() {
                strikes = strikes.saturating_add(1);
                let wait = backoff_secs(strikes);
                if strikes % 5 == 1 {
                    crate::logs::write("guard", &format!(
                        "主进程无心跳，第 {strikes} 次拉起（间隔 {wait}s）"
                    ));
                }
                // 给新进程一点时间写心跳；连续被秒杀时逐级拉长
                thread::sleep(Duration::from_secs(wait));
            } else {
                // 拉起失败（exe 被改名/隔离/ACL 拒绝）**不计入 strikes**：
                // 以前无论成败都计数，失败会被当成"已经试过了"，更快撞上上限。
                crate::logs::write("guard", "拉起主进程失败，2 秒后重试");
            }
        }
    }
    let _ = std::fs::remove_file(pid_path());
    let _ = std::fs::remove_file(hb_path());
}

/// 连续被结束时的退避间隔（秒）。
///
/// 前 3 次保持原来的 4 秒：正常崩溃恢复要快，用户不该等。
/// 之后按 15s → 60s → 240s 逐级拉长 —— 用户越是频繁杀主进程，
/// 守护越是慢慢来，但**始终还在**。
fn backoff_secs(strikes: u32) -> u64 {
    match strikes {
        0..=3 => 4,
        4..=6 => 15,
        7..=10 => 60,
        _ => 240,
    }
}

/// 复活主进程。返回是否真的把进程拉起来了。
///
/// 这里**不**直接调 ShellExecuteW 提权：守护进程是后台无窗口进程，
/// 由它弹 UAC 会在用户毫无预期的时候突然拦截屏幕。
/// 正确做法是普通拉起，让新主进程自己走 main() 里的提权流程
/// （带"120 秒内不重复弹窗"的失败标记）。
///
/// 另外：守护进程是主进程 spawn 出来的，**会继承主进程的权限**。
/// 主进程是管理员时，守护也是管理员，普通拉起出来的新主进程同样是管理员。
fn respawn_main() -> bool {
    // 守护自己是从一份改名的副本跑起来的，current_exe 指向的是那份副本 ——
    // 用它复活就等于把守护当主程序拉起来。优先用启动时传进来的 --main-exe。
    let target = MAIN_EXE
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .or_else(|| std::env::current_exe().ok());
    let Some(exe) = target else {
        crate::logs::write("guard", "没有可用的主程序路径，无法拉起");
        return false;
    };
    // 带 --respawn 标记：新实例据此知道"我是被守护拉起来的，不是用户启动的"，
    // 于是不会清掉"别复活"哨兵（否则守护下一轮又能把它复活）。
    match Command::new(exe).arg("--respawn").spawn() {
        Ok(_) => true,
        Err(e) => {
            crate::logs::write("guard", &format!("拉起主进程失败: {e}"));
            false
        }
    }
}

/// 守护进程启动时记下"主程序在哪"（`--main-exe`）
pub fn set_main_exe(p: &str) {
    let p = p.trim();
    if p.is_empty() {
        return;
    }
    if let Ok(mut g) = MAIN_EXE.lock() {
        *g = Some(PathBuf::from(p));
    }
}

/// 停止守护（解锁后调用）
/// 强制退出哨兵：主进程准备退出时写下这个文件。
///
/// 为什么需要它：主进程杀掉守护进程和守护进程决定"要复活主进程"之间
/// 存在一个时间差。守护每 2 秒查一次心跳，心跳文件一旦消失（主进程刚死）
/// 它就可能正好在这一刻决定复活——用户看到的就是"强制退出之后程序又回来了"。
/// 哨兵文件让守护在复活前先看一眼：这个退出是**故意的**，别复活。
fn quit_sentinel_path() -> PathBuf {
    cfg::data_dir().join("guard.quit")
}

/// 写哨兵：告诉守护"主进程是主动退出的，不要复活"
pub fn mark_quitting() {
    let _ = std::fs::write(quit_sentinel_path(), "1");
    set_quitting();
}

/// 清除哨兵（正常启动时调用，避免上一次强制退出的残留影响本次运行）
pub fn clear_quit_sentinel() {
    let _ = std::fs::remove_file(quit_sentinel_path());
}

/// 守护是否被告知"不要复活"
fn quit_requested() -> bool {
    quit_sentinel_path().exists()
}

pub fn stop_guard() {
    // 顺序很重要：先杀进程，再删心跳。
    //
    // 以前是先删心跳：万一 terminate 失败（权限不足），守护还活着但心跳没了，
    // 它下一轮（2 秒）就会看到 heartbeat_age() = 9999，判定"主进程死了"，
    // 于是把主进程复活 —— 正好是我们要避免的"退出后又自己回来"。
    // 现在终止失败时心跳照旧存在，守护只会安静地继续等。
    if let Some(p) = existing_guard() {
        if !proc::terminate(p) {
            // 权限不足时终止会失败。pid 文件绝不能删 —— 删了以后就再也定位不到这个
            // 孤儿守护，它会继续按心跳判定把主进程复活（用户看到"退出后又自己回来"）。
            // 留着 pid，下一次 stop_guard / 提权退出还能再试一次。
            crate::mask::mlog(&format!("守护进程 {p} 终止失败，保留 pid 以便下次重试"));
            return;
        }
    }
    let _ = std::fs::remove_file(hb_path());
    let _ = std::fs::remove_file(pid_path());
}

/// 强制退出进行中：置位后不再写心跳、不再拉起守护。
///
/// 没有这个标志会有一个很典型的"按了强制退出，程序又回来了"：
/// 强制退出会杀掉守护进程，但监控线程下一轮（poll 周期 300–5000ms）
/// 发现"还在锁定中"→ 又 `ensure_guard()` 把守护拉起来 →
/// 守护发现主进程心跳断了 → 又把主进程复活。
/// 置位后监控线程不再喂心跳，守护自然会因为"时段结束/解锁"而退出。
static QUITTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 标记：程序正在强制退出
pub fn set_quitting() {
    QUITTING.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// 是否正在强制退出
pub fn quitting() -> bool {
    QUITTING.load(std::sync::atomic::Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    // 固化锁定的判定函数搬去了 `discipline`，但用例留在这里 ——
    // 它们验证的是"guard 真的会拦"，而拦的正是这套判定。
    use crate::discipline::*;

    /// guard.pid 的两种格式都要能读：新格式带创建时间，老格式只有 pid
    #[test]
    fn parse_pid_file_accepts_both_formats() {
        assert_eq!(super::parse_pid_file("1234 1700000000"), Some((1234, 1_700_000_000)));
        assert_eq!(super::parse_pid_file("1234\n"), Some((1234, 0)));
        assert_eq!(super::parse_pid_file(" 1234   99 "), Some((1234, 99)));
        assert_eq!(super::parse_pid_file(""), None);
        assert_eq!(super::parse_pid_file("abc"), None);
    }

    use super::*;
    use crate::model::{ClockCfg, Config, HourPlan, Rule};

    fn now_at(weekday: u32, hour: u32, minute: u32) -> chrono::NaiveDateTime {
        // 2026-10-26 是周一（weekday=0）
        let base = chrono::NaiveDate::from_ymd_opt(2026, 10, 26).unwrap();
        (base + chrono::Duration::days(weekday as i64)).and_hms_opt(hour, minute, 0).unwrap()
    }

    /// 周三 10 点选中、60 分连续专注
    fn cfg_with_clock() -> Config {
        let mut c = Config::default();
        let mut days = vec![vec![HourPlan::default(); 24]; 7];
        days[2][10] = HourPlan { on: true, work: 60, brk: 0, from: 0, to: 60, seg: String::new(), wins: Vec::new() };
        c.settings.focus_clock = ClockCfg::with_days(true, days);
        c.rules = vec![Rule {
            id: "r1".into(),
            name: "测试规则".into(),
            enabled: true,
            ..Rule::default()
        }];
        c
    }

    #[test]
    fn in_window_cannot_disable_clock_switch() {
        let old = cfg_with_clock();
        let mut new = old.clone();
        new.settings.focus_clock.enabled = false;
        let v = discipline_violation_at(&old, &new, now_at(2, 10, 30));
        assert!(v.is_some(), "自律时段内不能关总开关");
        assert!(v.unwrap().contains("总开关"));
    }

    #[test]
    fn in_window_clock_switch_is_exactly_locked() {
        // 时段内总开关只有"保持不变"这一个合法状态
        let old = cfg_with_clock();
        let now = now_at(2, 10, 30);
        let mut same = old.clone();
        same.settings.focus_clock.enabled = true;
        assert!(
            discipline_violation_at(&old, &same, now).is_none(),
            "值没变 → 不算改动"
        );
        let mut off = old.clone();
        off.settings.focus_clock.enabled = false;
        assert!(
            discipline_violation_at(&old, &off, now).is_some(),
            "关掉总开关必须被拒"
        );
    }

    #[test]
    fn break_segment_is_locked_too() {
        // 50/10 的小时段：10 分休息段内同样不许动开关，
        // 否则"每小时有 10 分钟可以随便改"等于没锁
        let mut c = Config::default();
        let mut days = vec![vec![HourPlan::default(); 24]; 7];
        days[2][10] = HourPlan { on: true, work: 40, brk: 20, from: 0, to: 60, seg: String::new(), wins: Vec::new() };
        c.settings.focus_clock = ClockCfg::with_days(true, days);
        c.rules = vec![Rule {
            id: "r1".into(),
            name: "测试规则".into(),
            enabled: true,
            ..Rule::default()
        }];
        let now = now_at(2, 10, 45); // 40 分专注已过 → 休息段
        assert!(!crate::discipline::state(&c, &now).clock_on, "确实是休息段");
        let mut off = c.clone();
        off.settings.focus_clock.enabled = false;
        assert!(
            discipline_violation_at(&c, &off, now).is_some(),
            "休息段内也不能关总开关"
        );
        let mut rule_off = c.clone();
        rule_off.rules[0].enabled = false;
        assert!(
            discipline_violation_at(&c, &rule_off, now).is_some(),
            "休息段内也不能关规则"
        );
    }

    #[test]
    fn in_window_cannot_switch_or_delete_profile() {
        let mut old = cfg_with_clock();
        // 加第二套方案，当前仍用第一套
        let mut other = crate::model::ClockProfile::default();
        other.id = "p2".into();
        other.name = "另一套".into();
        other.days[2][10] = HourPlan { on: true, work: 60, brk: 0, from: 0, to: 60, seg: String::new(), wins: Vec::new() };
        old.settings.focus_clock.profiles.push(other);

        let now = now_at(2, 10, 30);
        let mut sw = old.clone();
        sw.settings.focus_clock.active = "p2".into();
        assert!(
            discipline_violation_at(&old, &sw, now).is_some(),
            "时段内不能切走正在生效的方案"
        );

        let mut del = old.clone();
        del.settings.focus_clock.profiles.remove(0);
        del.settings.focus_clock.active = "p2".into();
        assert!(
            discipline_violation_at(&old, &del, now).is_some(),
            "时段内不能删掉正在生效的方案"
        );

        // 改另一套（不生效的那套）不受影响
        let mut edit_other = old.clone();
        edit_other.settings.focus_clock.profiles[1].days[4][20].on = true;
        assert!(
            discipline_violation_at(&old, &edit_other, now).is_none(),
            "改没生效的那套方案不该被拦"
        );
    }

    #[test]
    fn in_window_cannot_toggle_rule_switch() {
        let old = cfg_with_clock();
        let now = now_at(2, 10, 30);
        let mut off = old.clone();
        off.rules[0].enabled = false;
        assert!(discipline_violation_at(&old, &off, now).is_some(), "不能关");

        let mut off_old = old.clone();
        off_old.rules[0].enabled = false;
        let mut on_new = off_old.clone();
        on_new.rules[0].enabled = true;
        let v = discipline_violation_at(&off_old, &on_new, now);
        assert!(v.is_some(), "时段内连「打开规则」也锁死（开关整体不可动）");
        assert!(v.unwrap().contains("锁定"));
    }

    #[test]
    fn in_window_cannot_disable_apply_rules() {
        let old = cfg_with_clock();
        let mut new = old.clone();
        new.settings.focus_clock.apply_rules = false;
        assert!(discipline_violation_at(&old, &new, now_at(2, 10, 30)).is_some());
    }

    #[test]
    fn in_window_cannot_clear_selected_slots() {
        let old = cfg_with_clock();
        let mut new = old.clone();
        new.settings.focus_clock.profiles[0].days[2][10].on = false;
        assert!(discipline_violation_at(&old, &new, now_at(2, 10, 30)).is_some());
    }

    #[test]
    fn in_window_cannot_change_running_hour_duration() {
        let old = cfg_with_clock();
        let mut new = old.clone();
        new.settings.focus_clock.profiles[0].days[2][10].work = 5;
        assert!(discipline_violation_at(&old, &new, now_at(2, 10, 30)).is_some());
    }

    #[test]
    fn in_window_cannot_disable_or_delete_enabled_rule() {
        let old = cfg_with_clock();
        let mut new = old.clone();
        new.rules[0].enabled = false;
        assert!(discipline_violation_at(&old, &new, now_at(2, 10, 30)).is_some());
        let mut new2 = old.clone();
        new2.rules.clear();
        assert!(discipline_violation_at(&old, &new2, now_at(2, 10, 30)).is_some());
    }

    #[test]
    fn in_window_cannot_remove_entries_from_active_rule() {
        use crate::model::{AppEntry, SiteEntry};
        let mut old = cfg_with_clock();
        old.rules[0].apps = vec![AppEntry {
            id: "a1".into(),
            kind: "name".into(),
            value: "douyin".into(),
            label: "抖音".into(),
        }];
        old.rules[0].sites = vec![SiteEntry {
            id: "s1".into(),
            pattern: "douyin.com".into(),
            label: "抖音".into(),
        }];
        let now = now_at(2, 10, 30);

        // 删软件
        let mut n1 = old.clone();
        n1.rules[0].apps.clear();
        let v = discipline_violation_at(&old, &n1, now).expect("删软件应被拒绝");
        assert!(v.contains("抖音"), "{v}");

        // 删网站
        let mut n2 = old.clone();
        n2.rules[0].sites.clear();
        assert!(discipline_violation_at(&old, &n2, now).is_some(), "删网站应被拒绝");

        // 加网站例外
        let mut n3 = old.clone();
        n3.rules[0].exceptions.push("douyin.com".into());
        assert!(discipline_violation_at(&old, &n3, now).is_some(), "新增例外应被拒绝");

        // 只加不减 → 放行（加条目是加强纪律）
        let mut n4 = old.clone();
        n4.rules[0].sites.push(SiteEntry {
            id: "s2".into(),
            pattern: "bilibili.com".into(),
            label: "B站".into(),
        });
        assert!(discipline_violation_at(&old, &n4, now).is_none(), "新增条目不该被拦");
    }

    #[test]
    fn outside_window_all_changes_allowed() {
        let old = cfg_with_clock();
        let mut new = old.clone();
        new.settings.focus_clock.enabled = false;
        new.rules.clear();
        assert!(discipline_violation_at(&old, &new, now_at(2, 11, 30)).is_none());
    }

    #[test]
    fn unrelated_settings_always_allowed() {
        let old = cfg_with_clock();
        let mut new = old.clone();
        new.settings.theme = "light".into();
        new.settings.poll_ms = 2000;
        assert!(discipline_violation_at(&old, &new, now_at(2, 10, 30)).is_none());
    }

    /// 「自律时段内允许退出」是这次新增的开关，默认开（保持历史行为）。
    /// 判定要跟着开关走：开着不拦、关掉才拦，时段外永远放行。
    #[test]
    fn exit_blocked_follows_allow_quit_switch() {
        let mut c = cfg_with_clock();
        // 关掉固化（hard）再测：固化是另一套更硬的锁，会盖住这个开关的判定
        c.rules[0].hard = false;
        assert!(exit_blocked_at(&c, now_at(2, 10, 30)).is_none(), "默认允许退出，时段内也不该拦");
        c.settings.allow_quit_in_session = false;
        assert!(exit_blocked_at(&c, now_at(2, 10, 30)).is_some(), "关掉开关后时段内必须退不掉");
        assert!(exit_blocked_at(&c, now_at(2, 11, 30)).is_none(), "时段外仍然可以退出");
    }

    /// 休息段同样属于"自律时间"：不能因为正好在休息就允许退出，那是个后门。
    #[test]
    fn quit_lock_covers_break_segment() {
        let mut c = cfg_with_clock();
        c.rules[0].hard = false;
        c.settings.allow_quit_in_session = false;
        c.settings.focus_clock.profiles[0].days[2][10] =
            HourPlan { on: true, work: 40, brk: 20, from: 0, to: 60, seg: String::new(), wins: Vec::new() };
        assert!(exit_blocked_at(&c, now_at(2, 10, 45)).is_some(), "休息段也属于自律时段");
    }

    /// 开关是单向的：时段内可以关掉（更严），不能再打开（那就是绕过退出禁令）。
    #[test]
    fn cannot_reopen_quit_switch_inside_window() {
        let mut old = cfg_with_clock();
        old.settings.allow_quit_in_session = false;
        let mut reopened = old.clone();
        reopened.settings.allow_quit_in_session = true;
        assert!(
            discipline_violation_at(&old, &reopened, now_at(2, 10, 30)).is_some(),
            "时段内不允许把退出权限放回来"
        );

        let mut old2 = cfg_with_clock();
        old2.settings.allow_quit_in_session = true;
        let mut hardened = old2.clone();
        hardened.settings.allow_quit_in_session = false;
        assert!(
            discipline_violation_at(&old2, &hardened, now_at(2, 10, 30)).is_none(),
            "时段内收紧（关掉允许退出）应该放行"
        );
    }

    /// `config_replace_blocked`（备份恢复 / 云同步下载）复用同一套判定，
    /// 这里锁住它依赖的两条语义：时段内不许削弱、时段外放行。
    #[test]
    fn weakening_config_rejected_inside_window() {
        let old = cfg_with_clock();
        let mut weakened = old.clone();
        weakened.rules[0].enabled = false;
        let now = now_at(2, 10, 30); // 周三 10:30，自律时段内
        assert!(
            discipline_violation_at(&old, &weakened, now).is_some(),
            "覆盖成'规则已关闭'的配置应被拒绝"
        );
    }

    #[test]
    fn equivalent_config_allowed_outside_window() {
        let old = cfg_with_clock();
        let now = now_at(2, 11, 30); // 时段外
        assert!(
            discipline_violation_at(&old, &old.clone(), now).is_none(),
            "同样的配置在时段外应放行"
        );
    }

    // ---- 固化（hard）只在自律时间生效：新语义的核心测试 ----

    /// 自律时间内 + 固化条目 → 锁定
    #[test]
    fn hard_lock_active_inside_discipline_time() {
        let mut c = cfg_with_clock();
        c.rules[0].hard = true;
        let info = lock_info_at(&c, now_at(2, 10, 30));
        assert!(info.locked, "自律时间内固化应生效：{info:?}");
        assert_eq!(info.names.len(), 1);
    }

    /// 自律时间外 + 固化条目 → **不锁**（自律规则只在自律时间生效）
    #[test]
    fn hard_lock_silent_outside_discipline_time() {
        let mut c = cfg_with_clock();
        c.rules[0].hard = true;
        // 周三 15 点：时钟只选了 10 点那段 → 不在自律时间
        let info = lock_info_at(&c, now_at(2, 15, 0));
        assert!(!info.locked, "自律时间外固化必须不生效：{info:?}");
    }

    /// 番茄休息段 → 不算自律时间，固化不生效
    #[test]
    fn hard_lock_silent_during_break() {
        let mut c = cfg_with_clock();
        c.rules[0].hard = true;
        // 把 10 点那段改成 40 专注 / 20 休息，10:45 落在休息段
        let mut days = vec![vec![HourPlan::default(); 24]; 7];
        days[2][10] = HourPlan { on: true, work: 40, brk: 20, from: 0, to: 60, seg: String::new(), wins: Vec::new() };
        c.settings.focus_clock = ClockCfg::with_days(true, days);
        let info = lock_info_at(&c, now_at(2, 10, 45));
        assert!(!info.locked, "休息段不算自律时间，不该锁：{info:?}");
    }

    /// 退出拦截：关掉「自律时段内允许退出」后，时段内禁止退出、时段外放行
    #[test]
    fn exit_allowed_outside_discipline_time() {
        let mut c = cfg_with_clock();
        c.rules[0].hard = false;
        c.settings.allow_quit_in_session = false;
        // 自律时间内（周三 10:20）→ 禁退
        assert!(
            exit_blocked_at(&c, now_at(2, 10, 20)).is_some(),
            "自律时间内应禁止退出"
        );
        // 自律时间外（周三 15:00）→ 允许退出
        assert!(
            exit_blocked_at(&c, now_at(2, 15, 0)).is_none(),
            "自律时间外应允许退出"
        );
    }
}
