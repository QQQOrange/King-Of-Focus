//! 数据目录与文件路径（纯路径计算，不读配置、不写日志、不问业务状态）
//!
//! 这些函数原先住在 `cfg.rs` 里，于是 `logs.rs` 和 `testmode.rs` 为了问一句
//! "文件该放哪"，就不得不 `use crate::cfg`；而 `cfg` 反过来又要写日志、
//! 又要问测试模式开没开 —— 三个模块围成一个圈，谁也没法单独读懂。
//!
//! 路径计算本来就不该知道"配置内容是什么"。抽出来之后依赖是单向的：
//!
//! ```text
//! paths  ←  cfg        (cfg 只管读/写/校验配置)
//!        ←  logs       (logs 只管往哪个目录追加)
//!        ←  testmode   (testmode 只管切换与合并)
//! ```
//!
//! 对外接口与原 `cfg::*` 完全一致，所以调用点不用改（`cfg` 里 re-export 了一次）。

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

pub const DATA_FOLDER: &str = "king of focus data";

/// 便携模式：所有数据都放在 exe 同级的 `king of focus data` 里。
/// 只有该目录不可写（比如装在 Program Files）时才退回 %APPDATA%。
fn resolve_data_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p = dir.join(DATA_FOLDER);
            if std::fs::create_dir_all(&p).is_ok() {
                let probe = p.join(".write-test");
                if std::fs::write(&probe, b"kof").is_ok() {
                    let _ = std::fs::remove_file(&probe);
                    return p;
                }
            }
        }
    }
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".to_string());
    let dir = PathBuf::from(base).join("KingOfFocus");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

/// 测试模式开关的**镜像**。
///
/// 权威值在 `testmode::on()`，但 `testmode` 要问 `prod_data_dir()`，
/// 不能反过来被路径模块依赖（那就是原来的环）。所以由 `testmode::set()`
/// 每次改状态时同步写这里一份，本模块只读不写。
static TEST_MODE: AtomicBool = AtomicBool::new(false);

pub fn set_test_mode(v: bool) {
    TEST_MODE.store(v, Ordering::Relaxed);
}

pub fn test_mode() -> bool {
    TEST_MODE.load(Ordering::Relaxed)
}

/// 正式数据目录（测试模式下也不变，用于合并/回滚）
pub fn prod_data_dir() -> PathBuf {
    DATA_DIR.get_or_init(resolve_data_dir).clone()
}

/// 当前生效的数据目录：测试模式下切到 `<生产目录>/test`
pub fn data_dir() -> PathBuf {
    let d = if test_mode() {
        prod_data_dir().join("test")
    } else {
        prod_data_dir()
    };
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn config_path() -> PathBuf {
    data_dir().join("config.json")
}

/// 同目录下的临时文件名（带 pid 与序号，避免并发撞名）。
///
/// 用途：所有"写正式文件"的地方都先写临时文件再 rename，
/// 否则中途崩溃/断电/杀软拦截会留下一份被截断的空文件。
pub(crate) fn unique_tmp(p: &std::path::Path) -> PathBuf {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let name = p
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "tmp".into());
    p.with_file_name(format!(".{name}.{}.{}.tmp", std::process::id(), n))
}
