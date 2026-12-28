//! 睡眠管理：睡眠时段内锁定 + 倒计时自动关机
//!
//! 与「自律时段」的区别：
//!   · 自律时段管的是"白天什么时候不许玩"，靠规则拦软件 / 网页；
//!   · 睡眠时段管的是"这台机器该关着了"，靠全屏锁定 + 关机兜底。
//!
//! 判定链条（每一环都必须成立才锁定）：
//!   1. 睡眠开关打开，且当前分钟落在 [from, to) 里（支持跨夜 23:00 → 07:00）
//!   2. 没有处在积分兑换买来的解锁窗口里（`Points::unlock_until`）
//!   3. 不是测试模式（测试模式下一切照常，方便调排班）
//!
//! 锁定之后开始倒计时：从"发现自己在睡眠时段内"那一刻算起（进程启动、
//! 系统从睡眠唤醒、或者时段刚刚开始），`countdown_min` 分钟之后关机。
//! 用户可以用积分买断一段时间（`points.unlock_until`），买断期间不锁也不关，
//! 买断结束后如果还在睡眠时段内，就重新开始一轮倒计时。
//!
//! 为什么要"重新武装"而不是从固定时刻算：笔记本合盖唤醒后，用户需要一点时间
//! 把手头的事收尾；从唤醒那一刻重新给满倒计时，才符合"我醒了，但我不该醒"的场景。

use crate::cfg;
use crate::model::{Config, SleepWindow};
use crate::shared::Shared;
use chrono::{Datelike, Local, Timelike};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tauri::Manager;

/// 关机指令发出后留给系统的时间（秒）。这段时间内还能用积分解锁 + `shutdown /a` 撤回。
pub const SHUTDOWN_GRACE_SECS: i64 = 30;

/// 副屏遮罩窗口的 label 前缀。
///
/// `sleep` 窗口是 `fullscreen: true` 的**单个** Tauri 窗口，而 Windows 的全屏
/// 只作用于它所在的那一块显示器。双屏/三屏用户睡眠时段可以继续用第二块屏 ——
/// 锁形同虚设。专注遮罩（`mask.rs`）早就是"每台显示器一个窗口"的做法，这里补上
/// 同一件事：主屏仍由 `sleep` 窗口负责（倒计时界面在那），其余每块屏各开一个
/// 纯黑置顶层。
const EXTRA_PREFIX: &str = "sleep-ext-";

/// 理论上不会有人接 16 块屏；用它当清理上界，避免"显示器数量变少后旧窗口留档"。
const EXTRA_MAX: usize = 16;

/// 当前已经铺出去的副屏矩形。用来判断"显示器布局变了没有"——
/// 一致就直接返回，不用每秒重建窗口。
static EXTRA_RECTS: Mutex<Vec<(i32, i32, u32, u32)>> = Mutex::new(Vec::new());

/// 两次 tick 间隔超过这个秒数 → 认为中途系统睡过去了，重新给满倒计时。
const RESUME_GAP_SECS: i64 = 120;

/// 倒计时的起点。
#[derive(Clone, Copy, Debug, Default)]
struct Arm {
    /// 这一轮从什么时候开始算（unix 秒）
    start: i64,
    /// 已经发过关机指令
    fired: bool,
    /// 这一轮属于**哪一段**（用段起点当 key）。
    ///
    /// 多段之后必须区分：午睡段结束时 `fired` 是 true，紧接着进夜间段，
    /// 如果还沿用上一轮的 fired，夜间段就永远不会关机——该锁的时候没锁，
    /// 这是这个功能最不能出的错。key 一变就重新武装。
    key: i64,
}

fn arm_slot() -> &'static Mutex<Option<Arm>> {
    static ARM: OnceLock<Mutex<Option<Arm>>> = OnceLock::new();
    ARM.get_or_init(|| Mutex::new(None))
}

/// 上一次 tick 的时间戳（用于识别"系统睡过去了"）
fn last_tick() -> &'static AtomicI64 {
    static T: OnceLock<AtomicI64> = OnceLock::new();
    T.get_or_init(|| AtomicI64::new(0))
}

#[link(name = "kernel32")]
extern "system" {
    fn GetTickCount64() -> u64;
}

/// 本次开机的时刻（unix 秒）。拿不到就退回"现在"。
pub fn boot_ts(now: i64) -> i64 {
    let up = uptime_secs();
    if up <= 0 || up > 60 * 60 * 24 * 400 {
        return now;
    }
    now - up
}

/// 本次开机已经过去多少秒（界面显示"刚开机 3 分钟"）
pub fn uptime_secs() -> i64 {
    let ms = unsafe { GetTickCount64() };
    if ms == 0 || ms > 60 * 60 * 24 * 400 {
        return 0;
    }
    (ms / 1000) as i64
}

/// 当前分钟数（当天 0:00 起）
fn minute_of_day() -> u32 {
    minute_of_ts(Local::now().timestamp())
}

/// 某个时间戳对应的"当天第几分钟"（本地时区）
fn minute_of_ts(ts: i64) -> u32 {
    chrono::DateTime::from_timestamp(ts, 0)
        .map(|x| {
            let t = x.with_timezone(&Local);
            t.hour() * 60 + t.minute()
        })
        .unwrap_or(0)
}

/// 某个时间戳是周几（0=周一 … 6=周日），和 `SleepWindow.days` 同一套下标。
fn weekday_of_ts(ts: i64) -> u32 {
    chrono::DateTime::from_timestamp(ts, 0)
        .map(|x| x.with_timezone(&Local).weekday().num_days_from_monday())
        .unwrap_or(0)
}

/// 这一轮睡眠时段的起点（用于界面显示"锁定自 23:00"）。
/// `from <= to` → 今天 from；`from > to` 跨夜 → 分钟数 < to 时算昨天开始的。
fn window_start_of(w: &SleepWindow, ts: i64) -> i64 {
    let min = minute_of_ts(ts) as i64;
    if w.from < w.to {
        return ts - (min - w.from as i64) * 60;
    }
    if min < w.to as i64 {
        // 已经过了半夜，这一轮是昨天开始的
        ts - (min + 24 * 60 - w.from as i64) * 60
    } else {
        ts - (min - w.from as i64) * 60
    }
}

/// 这一轮睡眠时段到什么时候结束（unix 秒）
fn window_end_of(w: &SleepWindow, ts: i64) -> i64 {
    let min = minute_of_ts(ts) as i64;
    let left = if w.from < w.to {
        w.to as i64 - min
    } else if min >= w.from as i64 {
        24 * 60 - min + w.to as i64
    } else {
        w.to as i64 - min
    };
    ts + left.max(0) * 60
}

/// 睡眠状态快照（界面 / sleep 窗口都读它）
#[derive(Clone, Debug)]
pub struct SleepState {
    pub enabled: bool,
    /// 当前是否落在睡眠时段内
    pub in_window: bool,
    /// 是否处于锁定（要挡屏、要倒计时）
    pub locked: bool,
    /// 解锁到什么时候（积分买断）
    pub unlocked_until: i64,
    /// 倒计时终点（unix 秒），0 = 还没开始
    pub deadline: i64,
    /// 还剩几秒
    pub remain: i64,
    /// 已经发过关机指令
    pub fired: bool,
    pub window_start: i64,
    pub window_end: i64,
    /// 这次会不会真的关机（关 = 只锁）
    pub will_shutdown: bool,
    /// 当前这一段自己的参数（多段时界面显示"这一段"的，而不是全局默认值）
    pub seg_from: u32,
    pub seg_to: u32,
    pub seg_countdown: u32,
    pub seg_shutdown: bool,
    pub seg_lock: bool,
    /// 当前段的名字（时间 + 周期），日志和文案用
    pub seg_label: String,
}

impl SleepState {
    pub fn to_json(&self, cfg: &Config) -> Value {
        let s = &cfg.settings.sleep;
        let price = if s.unlock_price <= 0 { 0 } else { s.unlock_price * s.unlock_min as i64 };
        // from / to / countdownMin / shutdown / lockScreen 一律给**当前段**的值。
        // 多段之后如果还报全局默认值，sleep 窗口就会显示"锁定至 07:00"而实际段是
        // 13:00–14:00 的午睡——界面说的时间不是正在生效的那个，比不显示更糟。
        json!({
            "enabled": self.enabled,
            "inWindow": self.in_window,
            "locked": self.locked,
            "unlockedUntil": self.unlocked_until,
            "deadline": self.deadline,
            "remain": self.remain.max(0),
            "fired": self.fired,
            "windowStart": self.window_start,
            "windowEnd": self.window_end,
            "willShutdown": self.will_shutdown,
            "from": self.seg_from,
            "to": self.seg_to,
            "countdownMin": self.seg_countdown,
            "unlockMin": s.unlock_min,
            "price": price,
            "balance": cfg.points.balance,
            "shutdown": self.seg_shutdown,
            "lockScreen": self.seg_lock,
            "segLabel": self.seg_label,
            "windows": s.windows.len(),
        })
    }
}

/// 计算当前睡眠状态。纯函数（除了读一次系统时钟），方便写单测。
/// 纯判定：现在是否该被睡眠时段锁住（不看倒计时，只看时段 + 解锁 + 开关）。
///
/// 单独拎出来是因为 `discipline::exit_blocked` 只有 `&Config` 可用（拿不到进程内的
/// 倒计时状态），而"能不能退出""能不能改设置"只取决于这一层。
pub fn locked_by_cfg(cfg: &Config, ts: i64) -> bool {
    if crate::testmode::on() {
        return false;
    }
    let s = &cfg.settings.sleep;
    // 锁不锁由**当前命中的那一段**决定：午睡段可能只想关机不想锁屏，
    // 夜间段才全屏锁。用全局 s.lock_screen 会把两段的策略混成一个。
    match s.active(minute_of_ts(ts), weekday_of_ts(ts)) {
        Some(w) => w.lock_screen && ts >= cfg.points.sleep_unlock_until,
        None => false,
    }
}

fn state_at(cfg: &Config, ts: i64, arm: Option<Arm>) -> SleepState {
    let s = &cfg.settings.sleep;
    let win = s.active(minute_of_ts(ts), weekday_of_ts(ts));
    let in_window = win.is_some();
    let unlocked_until = cfg.points.sleep_unlock_until;
    let unlocked = ts < unlocked_until;
    let locked = locked_by_cfg(cfg, ts);
    let countdown = win.as_ref().map(|w| w.countdown_min.max(1) as i64 * 60).unwrap_or(0);
    let (deadline, fired) = match arm {
        Some(a) if in_window && !unlocked => (a.start + countdown, a.fired),
        _ => (0, false),
    };
    let (seg_from, seg_to, seg_cd, seg_sd, seg_lk, seg_label, wstart, wend) = match win.as_ref() {
        Some(w) => (
            w.from,
            w.to,
            w.countdown_min,
            w.shutdown,
            w.lock_screen,
            format!("{}（{}）", w.label(), w.cycle_text()),
            window_start_of(w, ts),
            window_end_of(w, ts),
        ),
        None => (0, 0, 0, false, false, String::new(), 0, 0),
    };
    SleepState {
        enabled: s.enabled,
        in_window,
        locked,
        unlocked_until: if unlocked { unlocked_until } else { 0 },
        deadline,
        remain: if deadline > 0 { deadline - ts } else { 0 },
        fired,
        window_start: wstart,
        window_end: wend,
        will_shutdown: seg_sd && !cfg.settings.dry_run,
        seg_from,
        seg_to,
        seg_countdown: seg_cd,
        seg_shutdown: seg_sd,
        seg_lock: seg_lk,
        seg_label,
    }
}

/// 从 Shared 里取一份当前状态（会顺手推进倒计时状态机，但不产生副作用之外的关机）
pub fn snapshot(shared: &Shared) -> SleepState {
    let cfg = shared.config();
    let ts = Local::now().timestamp();
    let st = state_at(&cfg, ts, *arm_slot().lock().unwrap_or_else(|e| e.into_inner()));
    st
}

/// 是否处于睡眠锁定（`save_config`、退出等入口用它挡一下）
pub fn is_locked(shared: &Shared) -> bool {
    snapshot(shared).locked
}

/// 界面文案里的"锁定到几点 / 还剩多久"
pub fn summary(shared: &Shared) -> String {
    let st = snapshot(shared);
    if !st.in_window {
        return String::new();
    }
    let fmt = |ts: i64| {
        chrono::DateTime::from_timestamp(ts, 0)
            .map(|x| x.with_timezone(&Local).format("%H:%M").to_string())
            .unwrap_or_default()
    };
    if st.locked {
        format!("睡眠时段锁定中（至 {}）", fmt(st.window_end))
    } else if st.unlocked_until > 0 {
        format!("睡眠时段已用积分解锁至 {}", fmt(st.unlocked_until))
    } else {
        String::new()
    }
}

/// 发一次关机指令（`/s /t 30 /f`，30 秒内还能 `shutdown /a` 撤回）
fn fire_shutdown() -> bool {
    let mut cmd = std::process::Command::new("shutdown.exe");
    cmd.args(["/s", "/t", &SHUTDOWN_GRACE_SECS.to_string(), "/f"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(crate::proc::CREATE_NO_WINDOW);
    }
    cmd.status().map(|s| s.success()).unwrap_or(false)
}

/// 撤回已经排队的关机指令
fn abort_shutdown() {
    let mut cmd = std::process::Command::new("shutdown.exe");
    cmd.arg("/a");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(crate::proc::CREATE_NO_WINDOW);
    }
    let _ = cmd.status();
}

/// 用积分解锁睡眠时段。
///
/// `minutes = 0` → 用配置里的 `unlock_min`。
/// 价格 = 每分钟单价 × 分钟数（和自律时段那套"每天递增"分开算，
/// 因为睡眠是"整段的买断"，不是按紧张程度加价）。
pub fn unlock(shared: &Arc<Shared>, minutes: u32) -> Result<Value, String> {
    let now = Local::now().timestamp();
    // 校验 + 扣分 + 记解锁截止时间在配置写锁里一次完成，避免读快照 → 写回期间
    // 把后台刚加的积分覆盖掉（非原子写回）。
    let (price, mins, until, balance) = shared.update_config(|c| {
        let s = &c.settings.sleep;
        if s.active(minute_of_day(), weekday_of_ts(now)).is_none() {
            return Err("现在不在睡眠时段里，不用解锁".into());
        }
        if s.unlock_price <= 0 {
            return Err("这段睡眠没有开启积分解锁".into());
        }
        let mins = if minutes == 0 { s.unlock_min } else { minutes.clamp(5, 240) };
        let price = s.unlock_price * mins as i64;
        if c.points.balance < price {
            return Err(format!(
                "积分不够：需要 {price} 分，你现在有 {} 分",
                c.points.balance
            ));
        }
        c.points.balance -= price;
        // 不涨 unlock_count_today：那个计数是「自律时段解锁」的每天递增价格
        // （unlock_price 用它算下一次的价格），睡眠解锁和它是两套。
        // 以前在这里 +1，买一次睡眠解锁会把第二天自律解锁的价格也抬高。
        let until = Local::now().timestamp() + mins as i64 * 60;
        c.points.sleep_unlock_until = until;
        Ok((price, mins, until, c.points.balance))
    })?;
    // 已经排队关机的，赶紧撤回
    abort_shutdown();
    // 解锁窗口结束后要"重新开始一轮倒计时"，而不是接着段起点的旧账算：
    // 这里先把起点挪到现在，主循环在解锁期间每秒也会继续把它推到当下，
    // 于是买断一到点，倒计时是从 0 开始走的满时长。
    let seg_key = shared
        .config()
        .settings
        .sleep
        .active(minute_of_day(), weekday_of_ts(until))
        .as_ref()
        .map(|w| window_start_of(w, until))
        .unwrap_or(0);
    *arm_slot().lock().unwrap_or_else(|e| e.into_inner()) = Some(Arm {
        start: Local::now().timestamp(),
        fired: false,
        key: seg_key,
    });
    Ok(json!({
        "ok": true,
        "spent": price,
        "balance": balance,
        "until": until,
        "minutes": mins,
    }))
}

/// 铺满 / 收回**副屏**遮罩。可以在后台线程调用（真正的窗口操作会投回主线程）。
///
/// 主屏不动：倒计时界面在 `sleep` 窗口里，那一块屏由它负责。
/// 这里只处理"其余每一块显示器各盖一层纯黑置顶层"。
fn sync_extra_covers(app: &tauri::AppHandle, want: bool) {
    let desired: Vec<(i32, i32, u32, u32)> = if want {
        let Ok(mons) = app.available_monitors() else {
            return;
        };
        // 主屏 = `sleep` 窗口当前所在的那一块；取不到就退回系统主屏。
        // 两个都取不到时**不铺**——宁可少盖一层，也不能把倒计时界面盖住。
        let host = app
            .get_webview_window("sleep")
            .and_then(|w| w.current_monitor().ok().flatten())
            .or_else(|| app.primary_monitor().ok().flatten());
        let Some(host) = host else {
            return;
        };
        let hp = *host.position();
        mons.iter()
            .map(|m| {
                let p = *m.position();
                let s = *m.size();
                (p.x, p.y, s.width, s.height)
            })
            .filter(|r| (r.0, r.1) != (hp.x, hp.y))
            .collect()
    } else {
        Vec::new()
    };

    {
        let mut cur = EXTRA_RECTS.lock().unwrap_or_else(|e| e.into_inner());
        if *cur == desired {
            return; // 布局没变，连窗口都不用碰
        }
        *cur = desired.clone();
    }

    let app2 = app.clone();
    // 创建/关闭窗口必须在主线程；投回去之后不管成功与否都不影响锁屏本身。
    let _ = app.run_on_main_thread(move || {
        // 先无条件清掉所有可能存在的副屏遮罩：显示器从 3 块变 2 块时，
        // 多出来的那一层会留在屏幕上，把用户挡在一个不存在的窗口里。
        for i in 0..EXTRA_MAX {
            let label = format!("{EXTRA_PREFIX}{i}");
            if let Some(w) = app2.get_webview_window(&label) {
                // 用 destroy 而不是 close：close 会先发 CloseRequested 走事件流程，
                // 万一被某个监听器拦下，label 就一直占着，下面重建会直接报
                // "a window with label ... already exists"，副屏从此再也盖不上。
                let _ = w.destroy();
            }
        }
        for (i, r) in desired.iter().enumerate() {
            let label = format!("{EXTRA_PREFIX}{i}");
            let built = tauri::WebviewWindowBuilder::new(
                &app2,
                &label,
                tauri::WebviewUrl::App("sleep-blank.html".into()),
            )
            .title(crate::version::APP_NAME)
            .decorations(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(false)
            .shadow(false)
            .focused(false)
            .visible(false)
            .build();
            match built {
                Ok(w) => {
                    // 位置/尺寸用**物理像素**：显示器坐标本来就是物理的，
                    // 走逻辑像素会在 125%/150% 缩放下错位。
                    let _ = w.set_position(tauri::PhysicalPosition::new(r.0, r.1));
                    let _ = w.set_size(tauri::PhysicalSize::new(r.2, r.3));
                    let _ = w.show();
                }
                Err(e) => crate::logs::write("sleep", &format!("副屏遮罩创建失败: {e}")),
            }
        }
    });
}

/// 每秒一次：推进状态机、开关锁屏窗口、到点关机。
pub fn start(app: tauri::AppHandle, shared: Arc<Shared>) {
    std::thread::spawn(move || {
        let mut shown = false;
        loop {
            let ts = Local::now().timestamp();
            // 系统睡过去了（合盖 / 休眠）：这一轮重新给满倒计时
            let last = last_tick().load(Ordering::Relaxed);
            let resumed = last > 0 && ts - last > RESUME_GAP_SECS;
            // 系统时间被**往回调**（NTP 校正 / 手动改）：倒计时是按墙钟算的，
            // 往回跳会让 remain 变成一个很大的正数，那一轮永远到不了点，
            // 用户看着"还剩 3 小时"但关机永远不触发。按"刚醒来"同样处理。
            let rewound = last > 0 && ts < last - 5;
            if resumed || rewound {
                // 合盖/休眠回来：这一轮从"现在"重新给满倒计时。
                // 以前是清空 arm，主循环再按"段起点"武装 —— 段起点往往在几小时前，
                // 于是唤醒后的第一拍 remain 就是负的，机器立刻关机。
                if let Some(a) = arm_slot().lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
                    a.start = ts;
                    a.fired = false;
                }
            }
            last_tick().store(ts, Ordering::Relaxed);

            let cfg = shared.config();
            let s = &cfg.settings.sleep;
            let min = minute_of_day();
            let win = s.active(min, weekday_of_ts(ts));
            let in_window = win.is_some();
            let unlocked = ts < cfg.points.sleep_unlock_until;
            // 这一轮属于哪一段：用段起点当 key（同一段在整轮里恒定不变）
            let seg_key = win.as_ref().map(|w| window_start_of(w, ts)).unwrap_or(0);

            // ① 武装 / 解除
            {
                let mut a = arm_slot().lock().unwrap_or_else(|e| e.into_inner());
                if !in_window {
                    *a = None;
                } else if unlocked {
                    // 买断期间不锁不关，但也不能把这条记录扔掉：
                    // 留着它、把起点每秒推到当下，解锁一到点就是"满时长重新倒数"。
                    *a = Some(Arm { start: ts, fired: false, key: seg_key });
                } else if a.map(|x| x.key != seg_key).unwrap_or(true) {
                    // key 变了 = 换了一段（或刚进来）：重新给满倒计时。
                    // 起点取「开机时刻」和「这一段开始时刻」里较晚的那个：
                    // 开机 2 分钟就进睡眠时段 → 还剩 8 分钟；时段开始后才开机 → 从开机算。
                    // 这样才真的是"开机后 N 分钟内关机"，而不是"软件启动后 N 分钟"。
                    let started = boot_ts(ts).max(seg_key).min(ts);
                    *a = Some(Arm { start: started, fired: false, key: seg_key , ..Default::default() });
                }
            }
            let st = state_at(&cfg, ts, *arm_slot().lock().unwrap_or_else(|e| e.into_inner()));

            // ② 到点关机（只发一次）
            //
            // 判据是"在时段内、计时中、时间到了"，**不是**"被锁屏"：
            // 只关机不锁屏的时段（午睡常见）locked 恒为 false，以前永远不关机。
            // deadline > 0 恰好排除了"解锁中"（那会儿 remain 也是 0）。
            if st.in_window && st.deadline > 0 && st.remain <= 0 && !st.fired && st.will_shutdown {
                // 复核一遍再动手：上面那拍读到的配置可能是几十毫秒前的，
                // 用户刚好在这期间点了「积分解锁」——那个流程会 abort 已排队的关机，
                // 但主循环手里还是旧快照，真发出去就变成"积分扣了、机器照关"。
                let cfg2 = shared.config();
                let st2 = state_at(
                    &cfg2,
                    ts,
                    *arm_slot().lock().unwrap_or_else(|e| e.into_inner()),
                );
                let still = st2.in_window
                    && st2.deadline > 0
                    && st2.remain <= 0
                    && !st2.fired
                    && st2.will_shutdown;
                if still {
                    let ok = fire_shutdown();
                    if let Some(a) = arm_slot().lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
                        // 失败也要置位（否则每秒重试一次、提示刷屏），
                        // 但要把失败说出来：组策略禁止 shutdown.exe 时用户至少知道。
                        a.fired = true;
                    }
                    let en = crate::notify::is_en(&app);
                    let body = match (ok, en) {
                        (true, false) => "<b>倒计时结束</b><br>睡眠时段内这台电脑应该已经关掉了，30 秒后关机。",
                        (true, true) => "<b>Countdown finished</b><br>This computer should be off during sleep time — shutting down in 30 seconds.",
                        (false, false) => "<b>倒计时结束，但关机没有执行</b><br>通常是系统策略或权限拦住了关机命令，请手动关机。",
                        (false, true) => "<b>Countdown finished, but the shutdown did not run</b><br>A system policy or permission usually blocks it — please shut down manually.",
                    };
                    crate::notify::toast(
                        &app,
                        "app",
                        &crate::notify::tr(&app, "睡眠时段", "Sleep time"),
                        body,
                        &crate::notify::tr(&app, "睡眠管理", "Sleep schedule"),
                        8,
                    );
                }
            }
            // ③ 锁屏窗口：锁定期间常驻最上层，并且每 5 秒抢一次焦点
            //    （别的置顶窗口弹出来就会盖住它，那这层锁就形同虚设）
            let want = st.locked;
            if let Some(w) = app.get_webview_window("sleep") {
                if want {
                    if !shown {
                        let _ = w.show();
                        shown = true;
                    }
                    let _ = w.set_always_on_top(true);
                    if ts % 5 == 0 {
                        let _ = w.set_focus();
                    }
                } else if shown {
                    let _ = w.hide();
                    shown = false;
                }
            }
            // 副屏也要盖住：`sleep` 只是一块屏上的窗口，双屏用户原来能直接把
            // 另一块屏上的事情接着做完，"锁屏"等于没锁。这里逐屏铺纯黑置顶层。
            sync_extra_covers(&app, want);

            std::thread::sleep(Duration::from_secs(1));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    // 只有测试里用 Local.with_ymd_and_hms 造时间，放进来避免正式构建报未使用导入
    use chrono::TimeZone;

    fn with_sleep(from: u32, to: u32) -> Config {
        let mut c = Config::default();
        c.settings.sleep.enabled = true;
        c.settings.sleep.from = from;
        c.settings.sleep.to = to;
        c.settings.sleep.countdown_min = 10;
        c
    }

    /// 只关机不锁屏的时段也要到点关机。
    /// 以前关机条件写的是 `st.locked`，而 locked 要求 lock_screen，
    /// 于是"午睡只关机不锁屏"这种配置永远不会关机。
    #[test]
    fn shutdown_only_window_still_reaches_zero() {
        let mut c = with_sleep(0, 1440);
        c.settings.sleep.lock_screen = false;
        c.settings.sleep.shutdown = true;
        let ts = Local::now().timestamp();
        let st = state_at(&c, ts, Some(Arm { start: ts - 11 * 60, fired: false , ..Default::default() }));
        assert!(st.in_window, "应该在睡眠时段里");
        assert!(!st.locked, "这段不锁屏");
        assert!(st.deadline > 0, "倒计时该在走");
        assert!(st.remain <= 0, "已经超过 10 分钟");
        assert!(st.will_shutdown, "该关机");
    }

    /// 跨夜：23:00–07:00 覆盖 23:30 与 02:00，不覆盖 12:00
    #[test]
    fn window_wraps_midnight() {
        let c = with_sleep(23 * 60, 7 * 60);
        assert!(c.settings.sleep.covers_minute(23 * 60 + 30));
        assert!(c.settings.sleep.covers_minute(2 * 60));
        assert!(!c.settings.sleep.covers_minute(12 * 60));
        assert!(!c.settings.sleep.covers_minute(7 * 60), "右开区间，07:00 已经结束");
    }

    /// 起止相同 = 没有睡眠时段（不能理解成 24 小时，否则半夜开机就被关机）
    #[test]
    fn empty_window_never_covers() {
        let c = with_sleep(9 * 60, 9 * 60);
        for m in [0, 8 * 60, 9 * 60, 23 * 60] {
            assert!(!c.settings.sleep.covers_minute(m), "{m}");
        }
    }

    /// 倒计时：武装之后 remain 递减，归零后过期
    #[test]
    fn countdown_reaches_zero() {
        let mut c = with_sleep(0, 1440);
        c.settings.sleep.countdown_min = 10;
        let ts = Local::now().timestamp();
        let st = state_at(&c, ts, Some(Arm { start: ts - 60, fired: false , ..Default::default() }));
        // 已经过了 1 分钟 → 还剩 9 分钟（允许 ±2 秒的取整误差）
        assert!((st.remain - 9 * 60).abs() <= 2, "{}", st.remain);
        let st2 = state_at(&c, ts, Some(Arm { start: ts - 11 * 60, fired: false , ..Default::default() }));
        assert!(st2.remain < 0, "超过 10 分钟就该到点了");
    }

    /// 积分解锁期间：不锁、不关机
    #[test]
    fn unlock_suppresses_lock() {
        let mut c = with_sleep(0, 1440);
        let ts = Local::now().timestamp();
        c.points.sleep_unlock_until = ts + 600;
        let st = state_at(&c, ts, Some(Arm { start: ts, fired: false , ..Default::default() }));
        assert!(st.in_window);
        assert!(!st.locked, "解锁期间不该锁");
        assert_eq!(st.deadline, 0, "解锁期间不该有倒计时");
    }

    /// 锁定期间：既改不了设置（save_config 那一层），也不许退出程序
    #[test]
    fn exit_is_blocked_while_locked() {
        let mut c = with_sleep(0, 1440);
        let ts = Local::now().timestamp();
        assert!(locked_by_cfg(&c, ts));
        let now = Local::now().naive_local();
        let why = crate::discipline::exit_blocked_at(&c, now);
        assert!(why.is_some(), "睡眠锁定期间必须禁止退出");

        // 解锁之后立刻放行
        c.points.sleep_unlock_until = ts + 600;
        assert!(!locked_by_cfg(&c, ts));
        assert!(crate::discipline::exit_blocked_at(&c, now).is_none());
    }

    /* ── 多段睡眠 ── */

    fn multi_cfg() -> Config {
        let mut c = Config::default();
        c.settings.sleep.enabled = true;
        c.settings.sleep.windows = vec![
            // 午睡：不锁屏、只关机（5 分钟），这不是笔误——两段本来就该能配不同策略
            SleepWindow {
                id: "nap".into(),
                from: 13 * 60,
                to: 14 * 60,
                lock_screen: false,
                shutdown: true,
                countdown_min: 5,
                ..Default::default()
            },
            SleepWindow {
                id: "night".into(),
                from: 23 * 60,
                to: 7 * 60,
                lock_screen: true,
                shutdown: true,
                countdown_min: 10,
                ..Default::default()
            },
        ];
        c
    }

    /// 多段：各自命中自己的时间，跨夜那段也能命中凌晨
    #[test]
    fn multi_segments_hit_their_own_time() {
        let c = multi_cfg();
        let s = &c.settings.sleep;
        assert_eq!(s.active(13 * 60 + 30, 0).map(|w| w.id), Some("nap".into()));
        assert_eq!(s.active(23 * 60 + 30, 0).map(|w| w.id), Some("night".into()));
        // 周一凌晨 02:00 属于"周日入夜"那一轮 → 每天生效，照样命中
        assert_eq!(s.active(2 * 60, 0).map(|w| w.id), Some("night".into()));
        assert!(s.active(9 * 60, 0).is_none(), "09:00 两段都不在");
    }

    /// 每段的锁屏策略是独立的：午睡不锁屏，夜间锁
    #[test]
    fn lock_policy_is_per_segment() {
        let c = multi_cfg();
        let ts_at = |h: u32| {
            let n = Local::now();
            Local
                .with_ymd_and_hms(n.year(), n.month(), n.day(), h, 30, 0)
                .single()
                .unwrap()
                .timestamp()
        };
        assert!(!locked_by_cfg(&c, ts_at(13)), "午睡段关了锁屏，不该锁");
        assert!(locked_by_cfg(&c, ts_at(23)), "夜间段开着锁屏，必须锁");
    }

    /// 老配置（windows 为空）仍然走单段语义，一个字段都没变
    #[test]
    fn legacy_single_segment_still_works() {
        let c = with_sleep(23 * 60, 7 * 60);
        let s = &c.settings.sleep;
        assert!(s.windows.is_empty());
        assert_eq!(s.segments().len(), 1);
        assert!(s.active(2 * 60, 0).is_some());
        assert!(s.active(12 * 60, 0).is_none());
    }

    /// 多段覆盖了旧字段时，旧字段不再参与判定（避免"两套真相"）
    #[test]
    fn windows_override_legacy_fields() {
        let mut c = multi_cfg();
        c.settings.sleep.from = 9 * 60;
        c.settings.sleep.to = 10 * 60;
        let s = &c.settings.sleep;
        assert!(s.active(9 * 60 + 30, 0).is_none(), "旧字段不该再生效");
        assert!(s.active(13 * 60 + 30, 0).is_some());
    }

    /* ── 生效周期三模式 ── */

    /// 三种模式的判定投影：每天 / 仅工作日 / 指定
    #[test]
    fn cycle_mode_projection() {
        let mut w = SleepWindow::default();
        assert_eq!(w.cycle_mode(), "everyday");

        w.set_cycle_mode("workdays", None);
        assert_eq!(w.days, vec![0, 1, 2, 3, 4]);
        assert_eq!(w.cycle_mode(), "workdays");

        w.set_cycle_mode("custom", Some(&[6, 5]));
        assert_eq!(w.days, vec![5, 6], "自定义要先排序");
        assert_eq!(w.cycle_mode(), "custom");

        w.set_cycle_mode("everyday", None);
        assert!(w.days.is_empty());
        assert_eq!(w.cycle_mode(), "everyday");
    }

    /// custom 没有历史时给「周一三五」——不能给工作日全集，否则投影回 workdays，
    /// 用户点了"指定"却发现按钮跳回去，会以为没生效。
    #[test]
    fn custom_default_is_not_workdays() {
        let mut w = SleepWindow::default();
        w.set_cycle_mode("custom", None);
        assert_eq!(w.days, vec![0, 2, 4]);
        assert_eq!(w.cycle_mode(), "custom");
    }

    /// 用户在「指定」里勾成周一到周五，**仍然要保持「指定」**。
    ///
    /// 这是用户报过的 bug：以前靠 days 投影，集合恰好等于工作日就跳成
    /// 「仅工作日」，再点「指定」又立刻弹回去，看着像点不动。
    /// 现在模式是显式存储的，集合和模式互不影响。
    #[test]
    fn custom_stays_custom_even_when_it_looks_like_workdays() {
        let mut w = SleepWindow::default();
        w.set_cycle_mode("custom", Some(&[0, 1, 2, 3, 4]));
        assert_eq!(w.days, vec![0, 1, 2, 3, 4]);
        assert_eq!(w.cycle_mode(), "custom", "勾成工作日也不能跳成仅工作日");
        // 再点一次「指定」也还是「指定」（幂等，不会来回跳）
        w.set_cycle_mode("custom", Some(&[0, 1, 2, 3, 4]));
        assert_eq!(w.cycle_mode(), "custom");
    }

    /// 老数据没有 mode 字段：仍按 days 投影，升级后行为不变
    #[test]
    fn legacy_without_mode_still_projects() {
        let w = SleepWindow {
            days: vec![0, 1, 2, 3, 4],
            mode: String::new(),
            ..Default::default()
        };
        assert_eq!(w.cycle_mode(), "workdays");
        let w2 = SleepWindow {
            days: vec![0, 2],
            mode: String::new(),
            ..Default::default()
        };
        assert_eq!(w2.cycle_mode(), "custom");
    }

    /// 切模式**只动 days**，不许把时间/开关改掉（这是最容易写错的地方）
    #[test]
    fn cycle_switch_keeps_time_and_flags() {
        let mut w = SleepWindow {
            from: 22 * 60 + 30,
            to: 6 * 60 + 15,
            lock_screen: false,
            shutdown: false,
            countdown_min: 42,
            ..Default::default()
        };
        let before = (w.from, w.to, w.lock_screen, w.shutdown, w.countdown_min);
        w.set_cycle_mode("workdays", None);
        w.set_cycle_mode("custom", Some(&[2]));
        w.set_cycle_mode("everyday", None);
        assert_eq!(
            (w.from, w.to, w.lock_screen, w.shutdown, w.countdown_min),
            before
        );
    }

    /// 从"指定"切走再切回：恢复上一次的自定义集合，而不是清空或给工作日
    #[test]
    fn custom_mode_remembers_last_set() {
        let mut w = SleepWindow::default();
        w.set_cycle_mode("custom", Some(&[6, 0, 3]));
        assert_eq!(w.days, vec![0, 3, 6]);
        w.set_cycle_mode("everyday", None);
        assert!(w.days.is_empty());
        // 界面会把上一次的自定义集合传回来
        w.set_cycle_mode("custom", Some(&[0, 3, 6]));
        assert_eq!(w.days, vec![0, 3, 6]);
    }

    /// 跨夜 + 按星期：days 标的是**开始日**。
    /// 周一 23:00–07:00 → 周二凌晨 02:00 仍属于周一那轮；周一凌晨 02:00 不属于。
    #[test]
    fn cross_night_days_bind_to_start_day() {
        let mut w = SleepWindow {
            from: 23 * 60,
            to: 7 * 60,
            days: vec![0],
            ..Default::default()
        };
        assert!(w.covers(23 * 60 + 30, 0), "周一 23:30 = 周一那轮");
        assert!(w.covers(2 * 60, 1), "周二 02:00 仍是周一那轮");
        assert!(!w.covers(2 * 60, 0), "周一 02:00 是周日那轮，没标");
        assert!(!w.covers(23 * 60 + 30, 1), "周二 23:30 不在这轮的星期里");

        // 不跨夜时，星期就是当天
        w.from = 13 * 60;
        w.to = 14 * 60;
        assert!(w.covers(13 * 60 + 30, 0));
        assert!(!w.covers(13 * 60 + 30, 1));
    }

    /// 仅工作日：周六不触发、周五触发
    #[test]
    fn workdays_skip_weekend() {
        let mut w = SleepWindow {
            from: 23 * 60,
            to: 7 * 60,
            ..Default::default()
        };
        w.set_cycle_mode("workdays", None);
        assert!(w.covers(23 * 60 + 30, 4), "周五晚上该生效");
        assert!(!w.covers(23 * 60 + 30, 5), "周六晚上不该生效");
        // 周六凌晨属于周五那轮 → 仍然生效（周五晚睡到周六早上）
        assert!(w.covers(2 * 60, 5), "周六凌晨是周五那轮，必须生效");
    }

    /// 段被禁用 / 空段 → 不参与判定，也不会让整张表失效
    #[test]
    fn disabled_or_empty_segments_are_ignored() {
        let mut c = multi_cfg();
        c.settings.sleep.windows[1].enabled = false;
        let s = &c.settings.sleep;
        assert!(s.active(23 * 60 + 30, 0).is_none(), "禁用段不该命中");
        assert!(s.active(13 * 60 + 30, 0).is_some(), "其它段照常");

        c.settings.sleep.windows[0].to = c.settings.sleep.windows[0].from;
        assert!(c.settings.sleep.active(13 * 60 + 30, 0).is_none(), "空段不该命中");
    }

    /// 关掉睡眠开关 → 什么都不发生
    #[test]
    fn disabled_never_locks() {
        let mut c = with_sleep(0, 1440);
        c.settings.sleep.enabled = false;
        let ts = Local::now().timestamp();
        let st = state_at(&c, ts, Some(Arm { start: ts, fired: false , ..Default::default() }));
        assert!(!st.in_window);
        assert!(!st.locked);
    }
}
