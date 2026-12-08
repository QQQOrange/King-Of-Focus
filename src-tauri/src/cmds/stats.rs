//! 使用时长统计与日报 / 周报 / 年报。
//!
//! 从原来的 `cmds.rs`（2540 行）里拆出来的。命令本身一行没改，
//! 只是让"改遮罩的代码"和"改备份的代码"不再在同一个文件里互相踩。

use super::*;


// ---------------- 使用时长统计 ----------------

/// 日历（周 / 月）：逐日给出「这一天各软件用了多久、哪几段」
#[tauri::command]
pub fn stats_calendar(start: String, end: String, tab: String) -> Vec<crate::stats::CalDay> {
    crate::stats::calendar(&start, &end, &tab)
}


/// 热力图：一整年的「每天自律秒数」，**故意只回两个字段**。
///
/// 复用 `stats_calendar` 也能画，但它每天带着 items（软件明细），
/// 365 天就是几百 KB；热力图只需要深浅，没必要把明细搬一遍。
#[tauri::command]
pub fn stats_heatmap(start: String, end: String) -> Vec<(String, u64)> {
    let Ok(d0) = chrono::NaiveDate::parse_from_str(start.trim(), "%Y-%m-%d") else {
        return Vec::new();
    };
    let Ok(d1) = chrono::NaiveDate::parse_from_str(end.trim(), "%Y-%m-%d") else {
        return Vec::new();
    };
    let (d0, d1) = if d1 < d0 { (d1, d0) } else { (d0, d1) };
    // 上限与其它区间接口一致（一年 + 一天），防止 IPC 传个超长区间
    let d1 = if (d1 - d0).num_days() > 366 {
        d0 + chrono::Duration::days(366)
    } else {
        d1
    };
    let mut out = Vec::new();
    let mut cur = d0;
    while cur <= d1 {
        let key = cur.format("%Y-%m-%d").to_string();
        out.push((key.clone(), crate::stats::day_on_secs(&key)));
        cur += chrono::Duration::days(1);
    }
    out
}


#[tauri::command]
pub fn stats_range(shared: State<'_, Arc<Shared>>, start: String, end: String) -> Result<Value, String> {
    // 起止填反时直接拒绝。
    // 以前直接丢给 aggregate()，而 `while cur <= e` 一次都不跑 → 合计 0、
    // 页面写"这段时间还没有数据"，可同一页的周月网格（calendar 会 swap）却有数据，
    // 两边自相矛盾，用户以为统计坏了。
    if start.trim().is_empty() || end.trim().is_empty() {
        return Err("统计区间不完整".into());
    }
    if start > end {
        return Err("开始日期晚于结束日期".into());
    }
    let agg = crate::stats::aggregate(&shared, &start, &end);
    let on_secs: u64 = agg.on.iter().map(|s| s.secs).sum();
    let off_secs: u64 = agg.off.iter().map(|s| s.secs).sum();
    Ok(json!({
        "start": start,
        "end": end,
        "on": agg.on,
        "off": agg.off,
        "onSecs": on_secs,
        "offSecs": off_secs,
        "onHourly": agg.on_hourly.to_vec(),
        "offHourly": agg.off_hourly.to_vec(),
    }))
}


#[tauri::command]
pub fn report_list() -> Value {
    json!(crate::stats::list_reports())
}


#[tauri::command]
pub fn report_get(id: String) -> Value {
    match crate::stats::read_report(&id) {
        Some(r) => json!(r),
        None => Value::Null,
    }
}


#[tauri::command]
pub fn report_generate(
    shared: State<'_, Arc<Shared>>,
    period: String,
    start: String,
    end: String,
) -> Result<Value, String> {
    crate::stats::generate(&shared, &period, &start, &end).map(|r| json!(r))
}


#[tauri::command]
pub fn report_delete(id: String) -> Result<(), String> {
    crate::stats::delete_report(&id)
}


/// 把文件名里 Windows 不接受的字符换掉，并留一个兜底名。
/// 报告标题会带日期和"日报"这类词，通常没问题，但自定义标题可能是任意文本。
fn safe_file_name(title: &str, ext: &str) -> String {
    let mut s: String = title
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if (c as u32) < 0x20 => '_',
            c => c,
        })
        .collect();
    s = s.trim().trim_end_matches('.').to_string();
    if s.chars().count() > 80 {
        s = s.chars().take(80).collect();
    }
    if s.is_empty() {
        s = "报告".into();
    }
    format!("{s}.{ext}")
}


/// 导出报告：Markdown / 纯文本 / Word。
///
/// 三种格式都由 `report_out::blocks` 这同一份结构渲染，
/// 所以标题层级、段落、列表缩进一致；保存位置由用户在系统对话框里选。
#[tauri::command]
pub async fn report_export(app: AppHandle, id: String, format: String) -> Result<String, String> {
    let r = crate::stats::read_report(&id).ok_or_else(|| "报告不存在，可能已被删除".to_string())?;
    let (ext, label) = match format.as_str() {
        "md" | "markdown" => ("md", "Markdown"),
        "txt" | "text" => ("txt", "纯文本"),
        "docx" | "word" => ("docx", "Word 文档"),
        other => return Err(format!("不支持的导出格式：{other}")),
    };
    let picked = app
        .dialog()
        .file()
        .set_title("导出报告")
        .set_file_name(&safe_file_name(&r.title, ext))
        .add_filter(label, &[ext])
        .blocking_save_file();
    let path = picked.ok_or_else(|| "已取消导出".to_string())?;
    let mut p = std::path::PathBuf::from(path.to_string());
    // 用户可能手打了一个别的后缀（或没写），统一补成所选格式，
    // 否则 .docx 会变成一个打不开的裸文件
    let wrong = p
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| !s.eq_ignore_ascii_case(ext))
        .unwrap_or(true);
    if wrong {
        p.set_extension(ext);
    }
    let bs = crate::report_out::blocks(&r);
    let bytes = match ext {
        "md" => crate::report_out::markdown(&bs).into_bytes(),
        "txt" => crate::report_out::plain(&bs).into_bytes(),
        _ => crate::report_out::docx(&bs),
    };
    std::fs::write(&p, bytes).map_err(|e| format!("写入失败：{e}"))?;
    Ok(p.to_string_lossy().to_string())
}


#[tauri::command]
pub fn stats_dir_path() -> String {
    crate::stats::stats_dir().to_string_lossy().to_string()
}


#[tauri::command]
pub fn stats_flush(shared: State<'_, Arc<Shared>>) {
    crate::stats::flush(&shared);
}


/// 保存「战报图」：前端 canvas 画好，这里只负责解码 + 落盘。
#[tauri::command]
pub async fn poster_save(app: AppHandle, data_url: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = crate::poster::decode_png_data_url(&data_url)?;
        let name = format!(
            "kof-report-{}.png",
            chrono::Local::now().format("%Y%m%d-%H%M")
        );
        let picked = app
            .dialog()
            .file()
            .set_title("保存战报图（可直接发出去）")
            .set_file_name(&name)
            .add_filter("图片", &["png"])
            .blocking_save_file();
        let path = picked.ok_or_else(|| "已取消保存".to_string())?;
        let mut p = std::path::PathBuf::from(path.to_string());
        if p.extension().is_none() {
            p.set_extension("png");
        }
        std::fs::write(&p, bytes).map_err(|e| format!("写入失败：{e}"))?;
        crate::logs::write("poster", &format!("保存战报图 → {}", p.display()));
        Ok(p.to_string_lossy().to_string())
    })
    .await
    .map_err(|_| "保存线程异常退出".to_string())?
}
