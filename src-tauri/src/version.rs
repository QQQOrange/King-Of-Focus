//! 版本与作者信息（关于页 / 自动更新共用）

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DEVELOPER: &str = "QQQOrange";
pub const REPO_NAME: &str = "QQQOrange/King-Of-Focus";
pub const REPO_URL: &str = "https://github.com/QQQOrange/King-Of-Focus";
pub const TOKEN_DOC_URL: &str =
    "https://docs.github.com/zh/authentication/keeping-your-account-and-data-secure/managing-your-personal-access-tokens";
/// 本次版本的发布时间（发版时同步修改）
///
/// 这个值会被「关于」页当作"本版本更新时间/构建日期"显示给用户。
/// 曾经从 0.1.89 到 0.1.125 一直是 "2026-11-02"，整整 37 个版本没人改过 ——
/// 因为 release.py 只校验版本号、校验产物哈希，唯独不看这个字段。
/// 现在 `release_meta.py check` 会拿它和 tag 的日期比对，忘了改会直接红。
pub const BUILD_DATE: &str = "2026-12-08";
pub const APP_NAME: &str = "King Of Focus";
