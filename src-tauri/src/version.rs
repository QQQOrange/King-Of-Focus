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

/// 语义化版本比较，返回 1 / 0 / -1
///
/// 放在这里而不是 `update.rs`：`updsel`（挑哪个资产）也要比版本，
/// 而它不该反过来依赖"执行更新"的模块 —— 那样两个模块互相 use，谁也没法单独看懂。
/// 版本比较本身是纯字符串计算，跟网络、下载、安装都没关系。
pub fn cmp_ver(a: &str, b: &str) -> i32 {
    fn parse(s: &str) -> Vec<i64> {
        s.trim()
            .trim_start_matches(['v', 'V'])
            .split(['.', '-', '+'])
            .take(3)
            .map(|x| x.parse::<i64>().unwrap_or(0))
            .collect()
    }
    let (pa, pb) = (parse(a), parse(b));
    for i in 0..3 {
        let x = *pa.get(i).unwrap_or(&0);
        let y = *pb.get(i).unwrap_or(&0);
        if x != y {
            return if x > y { 1 } else { -1 };
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 版本比较必须按**数字**比，不能按字符串。
    /// `1.0.10` vs `1.0.9` 按字符串比会得出"更旧"，用户会收不到更新。
    #[test]
    fn version_compare_is_numeric() {
        assert_eq!(cmp_ver("1.0.10", "1.0.9"), 1);
        assert_eq!(cmp_ver("1.0.9", "1.0.10"), -1);
        assert_eq!(cmp_ver("v1.2.3", "1.2.3"), 0, "v 前缀不影响结果");
        assert_eq!(cmp_ver("1.2", "1.2.0"), 0, "缺的段按 0 补");
        assert_eq!(cmp_ver("0.1.29", "0.1.28"), 1);
        assert_eq!(cmp_ver("", "0.0.0"), 0, "空串不能 panic");
        assert_eq!(cmp_ver("1.2.3-beta.1", "1.2.3"), 0, "预发布按主版本比");
    }
}
