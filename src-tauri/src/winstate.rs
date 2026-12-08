//! 记住主窗口的位置和大小。
//!
//! ## 为什么单独存一个文件，而不是塞进 config
//!
//! 配置是**会同步的**（云同步 / 跨设备备份）。窗口几何属于"这台机器、这块屏幕"，
//! 同步过去只会在另一台机器上把窗口摆到屏幕外。所以单独存 `window.json`，
//! 不参与任何同步。
//!
//! ## 为什么要校验
//!
//! 用户可能把窗口放在第二块显示器上，然后拔掉那块屏。存下来的坐标落在当前
//! 所有显示器的并集之外时，窗口会"消失"（能看到任务栏图标，点了也不出来）。
//! 所以恢复前先和现有显示器比对，越界就只恢复大小并居中。

use std::sync::Mutex;
use tauri::{PhysicalPosition, PhysicalSize, WebviewWindow};

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct WinState {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub maximized: bool,
}

/// 防抖：拖拽/缩放会连发几十个事件，只有停下来才写盘。
static LAST_SAVE: Mutex<Option<std::time::Instant>> = Mutex::new(None);

fn path() -> std::path::PathBuf {
    crate::cfg::data_dir().join("window.json")
}

/// 保存当前窗口几何（最大化时也记下"恢复后"的尺寸，不然下次取消最大化会变成全屏大小）
pub fn save(win: &WebviewWindow) {
    let Ok(maximized) = win.is_maximized() else {
        return;
    };
    // 最大化状态下 inner_size 是屏幕大小：这时**不覆盖**已存的尺寸，
    // 只把 maximized 置 true，用户取消最大化才能回到原来的大小。
    let prev = load().unwrap_or_default();
    let (w, h) = if maximized && prev.w > 0 && prev.h > 0 {
        (prev.w, prev.h)
    } else {
        match win.inner_size() {
            Ok(s) => (s.width, s.height),
            Err(_) => (prev.w, prev.h),
        }
    };
    let (x, y) = if maximized && prev.w > 0 {
        (prev.x, prev.y)
    } else {
        match win.outer_position() {
            Ok(p) => (p.x, p.y),
            Err(_) => (prev.x, prev.y),
        }
    };
    let s = WinState {
        x,
        y,
        w,
        h,
        maximized,
    };
    if s.w < 320 || s.h < 240 {
        return; // 最小化/异常状态，别把垃圾写进去
    }
    let _ = std::fs::write(path(), serde_json::to_string_pretty(&s).unwrap_or_default());
}

/// 拖动/缩放时的入口：最多每 700ms 写一次（停手后还会再写一次，见 main 的 Moved 分支）
pub fn save_debounced(win: &WebviewWindow) {
    let ok = match LAST_SAVE.lock() {
        Ok(mut g) => match *g {
            Some(t) if t.elapsed().as_millis() < 700 => false,
            _ => {
                *g = Some(std::time::Instant::now());
                true
            }
        },
        Err(_) => true,
    };
    if ok {
        save(win);
    }
}

pub fn load() -> Option<WinState> {
    let s = std::fs::read_to_string(path()).ok()?;
    serde_json::from_str(&s).ok()
}

/// 启动时恢复。越界或尺寸异常一律不恢复（宁可居中，也不要窗口跑到屏幕外）
pub fn restore(win: &WebviewWindow) {
    let Some(st) = load() else { return };
    if st.w < 320 || st.h < 240 {
        return;
    }
    // 目标屏：存下来的坐标还落在某块屏上就用那块，否则用主屏。
    // 以前这里直接 `set_size(存下来的宽高)`，"在这台 2560×1440 上存下大窗口、
    // 换到 1366×768 的笔记本打开"就会得到一个比屏幕还大的窗口：
    // 右下角的按钮永远点不到，而 minWidth/minHeight 又把窗口钉死在
    // 1060×690 —— 想拖小都拖不动。所以先按目标屏把尺寸夹一遍。
    let target = target_monitor(win, st.x, st.y);
    let (sw, sh) = target.map(|r| (r.2, r.3)).unwrap_or((0, 0));
    let (w, h) = if sw > 0 && sh > 0 {
        clamp_size(st.w, st.h, sw, sh)
    } else {
        (st.w, st.h)
    };
    // 先定大小：给它一个合法的初始尺寸，再决定位置
    let _ = win.set_size(PhysicalSize::new(w, h));
    if let Some((mx, my, mw, mh)) = target {
        // 位置也要夹：窗口比屏宽时，左边缘必须落在屏内，
        // 否则标题栏跑到屏幕外，跟"窗口丢了"是一个结果。
        let (x, y) = clamp_pos(st.x, st.y, w, h, mx, my, mw, mh);
        let _ = win.set_position(PhysicalPosition::new(x, y));
    } else {
        let _ = win.center();
    }
    if st.maximized {
        let _ = win.maximize();
    }
}

/// 把窗口尺寸夹到一块屏里。小于"最小可用尺寸"的也不用往上抬 ——
/// 那是 tauri.conf 里 minWidth/minHeight 的职责，这里只负责"别比屏还大"。
fn clamp_size(w: u32, h: u32, mw: u32, mh: u32) -> (u32, u32) {
    // 留一点余量给任务栏/标题栏：正好等于屏宽时最大化按钮会被屏幕边缘切掉
    let max_w = mw.saturating_sub(16).max(320);
    let max_h = mh.saturating_sub(48).max(240);
    (w.min(max_w).max(320), h.min(max_h).max(240))
}

/// 把窗口位置夹进这块屏：保证左边缘和标题栏都在屏内。
fn clamp_pos(
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    mx: i32,
    my: i32,
    mw: u32,
    mh: u32,
) -> (i32, i32) {
    let max_x = mx.saturating_add(mw as i32) - (w.min(mw) as i32).max(120);
    let max_y = my.saturating_add(mh as i32) - (h.min(mh) as i32).max(80);
    (x.clamp(mx, max_x.max(mx)), y.clamp(my, max_y.max(my)))
}

/// 存下来的坐标落在哪块屏上（返回 (x, y, w, h)）；一块都不落就返回主屏。
fn target_monitor(win: &WebviewWindow, x: i32, y: i32) -> Option<(i32, i32, u32, u32)> {
    let rect = |m: &tauri::Monitor| {
        let p = m.position();
        let s = m.size();
        (p.x, p.y, s.width, s.height)
    };
    if let Ok(ms) = win.available_monitors() {
        for m in ms.iter() {
            let r = rect(m);
            if title_bar_visible(r.0, r.1, r.2, r.3, x, y) {
                return Some(r);
            }
        }
    }
    win.primary_monitor().ok().flatten().map(|m| rect(&m))
}

/// 标题栏左上角往右下挪 (60, 20) 的那个点，是否落在显示器矩形里。
///
/// 抽成纯函数是为了能直接测——`on_screen` 要真的建一块屏才能跑，
/// 而"窗口跑到屏幕外"这种回归恰恰不该只能靠手动试。
fn title_bar_visible(mx: i32, my: i32, mw: u32, mh: u32, x: i32, y: i32) -> bool {
    let probe_x = x + 60;
    let probe_y = y + 20;
    probe_x >= mx
        && probe_y >= my
        && probe_x < mx.saturating_add(mw as i32)
        && probe_y < my.saturating_add(mh as i32)
}

#[cfg(test)]
mod tests {
    use super::{clamp_pos, clamp_size, title_bar_visible};

    #[test]
    fn 屏幕内的位置算可见() {
        assert!(title_bar_visible(0, 0, 1920, 1080, 100, 80));
    }

    #[test]
    fn 完全在屏幕外算不可见() {
        // 第二块屏拔掉之后，存下来的 x 还在 2000 多
        assert!(!title_bar_visible(0, 0, 1920, 1080, 2400, 100));
        assert!(!title_bar_visible(0, 0, 1920, 1080, -800, 100));
    }

    #[test]
    fn 只露出标题栏一角也算可见() {
        // 窗口左边大半在屏幕外，但标题栏还露着 60px —— 用户抓得到
        assert!(title_bar_visible(0, 0, 1920, 1080, -30, 40));
    }

    #[test]
    fn 副屏坐标按副屏的矩形判断() {
        assert!(title_bar_visible(1920, 0, 1920, 1080, 2000, 100));
        assert!(!title_bar_visible(1920, 0, 1920, 1080, 100, 100));
    }

    /// 换到小屏之后，存下来的大尺寸要被夹住 —— 否则窗口比屏幕还大，
    /// 右下角的按钮永远点不到。
    #[test]
    fn 大窗口在小屏上被夹住() {
        let (w, h) = clamp_size(2560, 1440, 1366, 768);
        assert!(w <= 1366 && h <= 768, "夹后仍是 {w}x{h}");
        assert!(h <= 720, "要给任务栏留出高度：{h}");
    }

    /// 反过来不放大：小窗口在大屏上保持原样。
    #[test]
    fn 小窗口在大屏上不被放大() {
        let (w, h) = clamp_size(1240, 830, 2560, 1440);
        assert_eq!((w, h), (1240, 830));
    }

    /// 位置也要夹：横坐标不能把标题栏推到屏幕右边界之外。
    #[test]
    fn 位置被夹回屏幕里() {
        let (x, y) = clamp_pos(2400, 100, 1240, 830, 0, 0, 1920, 1080);
        assert!(x < 1920, "x={x} 应该落在屏内");
        assert!(x >= 0);
        assert_eq!(y, 100, "纵向本来就合法，不该被改");
    }

    /// 负数坐标（窗口在左侧屏外的老记录）要拉回屏内。
    #[test]
    fn 负坐标被拉回屏幕里() {
        let (x, y) = clamp_pos(-800, -300, 1240, 830, 0, 0, 1920, 1080);
        assert_eq!((x, y), (0, 0));
    }
}
