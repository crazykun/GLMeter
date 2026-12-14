//! 平台无关的 UI 状态与菜单模型。
//!
//! 两个后端（Linux: ksni / Windows+macOS: tray-icon）都从这里取数据：
//! - [`menu_entries`] 生成菜单结构
//! - [`title_text`]   生成托盘显示文字（模板可配置）
//! - [`tooltip`]      生成悬停提示内容

use crate::api::QuotaSnapshot;
use crate::config::Config;
use chrono::{DateTime, Duration, Local};
use std::path::PathBuf;

#[cfg(target_os = "linux")]
pub mod sni;
#[cfg(any(target_os = "windows", target_os = "macos"))]
pub mod trayicon;

pub const ID_ACTIVATE: &str = "activate";
pub const ID_REFRESH: &str = "refresh";
pub const ID_CHECK_UPDATE: &str = "check_update";
pub const ID_VIEW_UPDATE: &str = "view_update";
pub const ID_SETTINGS: &str = "settings";
pub const ID_CONFIG: &str = "config";
pub const ID_ABOUT: &str = "about";
pub const ID_QUIT: &str = "quit";
pub const ID_USE_RESET_5H: &str = "use_reset_5h";
pub const ID_USE_RESET_WEEK: &str = "use_reset_week";
pub const ID_RESET_SITE: &str = "reset_site";

/// 官网用量统计页（重置卡管理兜底入口 + 关于窗口）
pub const USAGE_SITE_URL: &str = "https://www.bigmodel.cn/coding-plan/personal/usage";
/// 邀请注册 GLM Coding Plan（关于窗口入口）
pub const INVITE_URL: &str =
    "https://www.bigmodel.cn/invite?icode=f29CfZ4kBFQdMSoleW%2FTKmczbXFgPRGIalpycrEwJ28%3D";

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const REPO_URL: &str = "https://github.com/crazykun/GLMeter";
/// Release 页（更新检查跳转目标，始终指向最新版）
pub const RELEASES_URL: &str = "https://github.com/crazykun/GLMeter/releases/latest";

pub enum Status {
    Loading,
    NoKey,
    Ok(QuotaSnapshot),
    Err(String),
}

/// 一次更新检查的结果
pub enum UpdateStatus {
    /// 当前版本已是最新
    Latest,
    /// 有新版本（latest 为去 v 前缀的版本号，url 为对应 Release 页）
    Newer { latest: String, url: String },
    /// 检查失败（网络/限频等）
    Failed(String),
}

pub struct UpdateInfo {
    pub checked_at: DateTime<Local>,
    pub status: UpdateStatus,
}

pub struct UiState {
    pub cfg: Config,
    pub cfg_path: PathBuf,
    pub status: Status,
    pub busy: Option<String>,
    /// 最近一次更新检查的结果（None = 尚未检查过）
    pub update: Option<UpdateInfo>,
}

impl UiState {
    pub fn new(cfg: Config, cfg_path: PathBuf) -> Self {
        let status = if cfg.configured() {
            Status::Loading
        } else {
            Status::NoKey
        };
        Self {
            cfg,
            cfg_path,
            status,
            busy: None,
            update: None,
        }
    }
}

/// 与平台无关的菜单模型项
pub enum MenuEntry {
    /// 不可点击的信息行
    Info(String),
    /// 可点击按钮（id 对应 ID_* 常量）
    Button {
        id: &'static str,
        text: String,
    },
    Separator,
}

impl MenuEntry {
    /// 结构指纹：不看文本，仅看行类型（用于判断是否需要重建菜单）
    /// （仅 Windows/macOS 后端使用，Linux 的 DBusMenu 按需拉取无需指纹）
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    pub fn kind(&self) -> u8 {
        match self {
            MenuEntry::Info(_) => b'i',
            MenuEntry::Button { .. } => b'b',
            MenuEntry::Separator => b's',
        }
    }
}

/// 菜单图标约定：只用单色字形（↻ ↩ ↗ ✎ ⚙ ℹ ✕ ✓），避免 macOS 上彩色
/// emoji（⚡📝🔍 等）与单色字形混排显得杂乱。⚡ ⚠ ⏳ ⚙ ℹ 这类有彩色
/// 默认样式的字符，须在字符串里追加 `\u{FE0E}`（VS15）强制文本样式；
/// 📝 🔍 🆕 等纯 emoji 码位没有单色字形，只能换成上面的单色符号。
pub fn menu_entries(state: &UiState) -> Vec<MenuEntry> {
    let mut v = Vec::new();
    match &state.status {
        Status::Loading => {
            v.push(MenuEntry::Info("加载中…".into()));
        }
        Status::NoKey => {
            v.push(MenuEntry::Info("未配置 API Key".into()));
            v.push(MenuEntry::Info(format!(
                "配置文件: {}",
                state.cfg_path.display()
            )));
            v.push(MenuEntry::Info(
                "填入 api_key 保存后，点击「刷新」即可".into(),
            ));
        }
        Status::Err(msg) => {
            for line in wrap(msg, 28).into_iter().take(3) {
                v.push(MenuEntry::Info(format!("⚠\u{FE0E} {line}")));
            }
        }
        Status::Ok(s) => {
            v.push(MenuEntry::Info(format!(
                "GLM Coding Plan · {} 套餐",
                level_text(s)
            )));
            v.push(MenuEntry::Separator);
            for w in &s.windows {
                v.push(MenuEntry::Info(format!(
                    "{} {} 剩余 {}",
                    w.label,
                    bar(100.0 - w.used_pct, 12),
                    pct(100.0 - w.used_pct)
                )));
                match w.next_reset {
                    Some(dt) => v.push(MenuEntry::Info(format!(
                        "  ↻ 重置 {}（{}后）",
                        fmt_reset(&dt),
                        countdown(&dt)
                    ))),
                    None => v.push(MenuEntry::Info(
                        "  ↻ 未激活，点下方「激活额度」开始计算".into(),
                    )),
                }
            }
            if let Some(mcp) = &s.mcp {
                v.push(MenuEntry::Separator);
                v.push(MenuEntry::Info(format!(
                    "MCP 月额度 {} {}/{} 次",
                    bar(100.0 - mcp.used_pct, 12),
                    mcp.used,
                    mcp.total
                )));
                if !mcp.details.is_empty() {
                    let tools: Vec<String> = mcp
                        .details
                        .iter()
                        .map(|(n, u)| format!("{n} {u}"))
                        .collect();
                    v.push(MenuEntry::Info(format!("  · {}", tools.join(" · "))));
                }
                if let Some(dt) = mcp.next_reset {
                    v.push(MenuEntry::Info(format!("  ↻ 重置 {}", fmt_reset(&dt))));
                }
            }
            push_reset_entries(&mut v, s, state.cfg.base_url.contains("bigmodel.cn"));
        }
    }

    v.push(MenuEntry::Separator);
    if let Some(busy) = &state.busy {
        v.push(MenuEntry::Info(format!("⏳\u{FE0E} {busy}")));
    }
    v.push(MenuEntry::Button {
        id: ID_ACTIVATE,
        text: activate_text(state).into(),
    });
    // 上次刷新时间挂在「立即刷新」按钮上：动作与反馈在同一行
    let refreshed_at = match &state.status {
        Status::Ok(s) => format!("（更新于 {}）", s.fetched_at.format("%H:%M:%S")),
        _ => String::new(),
    };
    v.push(MenuEntry::Button {
        id: ID_REFRESH,
        text: format!("↻ 立即刷新{refreshed_at}"),
    });
    v.push(MenuEntry::Button {
        id: ID_SETTINGS,
        text: "⚙\u{FE0E} 设置".into(),
    });
    v.push(MenuEntry::Button {
        id: ID_CONFIG,
        text: "✎ 打开配置文件".into(),
    });
    // 更新 / 关于 / 退出：独立分组
    v.push(MenuEntry::Separator);
    // 更新入口合一行：发现新版本 → 该行变为直达 Release 页的入口（手动检查
    // 不再单独占行：Release 页永远显示最新版，自动检查也照常跑）；否则为
    // 手动检查入口，检查结果像「立即刷新（更新于…）」一样挂在按钮上
    match state.update.as_ref().map(|i| &i.status) {
        Some(UpdateStatus::Newer { latest, .. }) => v.push(MenuEntry::Button {
            id: ID_VIEW_UPDATE,
            text: format!("↗ 新版本 v{latest} 可用 · 点击前往更新"),
        }),
        status => v.push(MenuEntry::Button {
            id: ID_CHECK_UPDATE,
            text: match status {
                Some(UpdateStatus::Latest) => format!("↻ 检查更新（✓ 已是最新 v{VERSION}）"),
                Some(UpdateStatus::Failed(e)) => format!(
                    "↻ 检查更新（⚠\u{FE0E} {}）",
                    e.chars().take(16).collect::<String>()
                ),
                _ => "↻ 检查更新".to_string(),
            },
        }),
    }
    v.push(MenuEntry::Button {
        id: ID_ABOUT,
        // 点击 → 弹出关于窗口（版本 + 官网用量 / 邀请注册 / GitHub 入口）
        text: format!("ℹ\u{FE0E} 关于 GLMeter v{VERSION}"),
    });
    v.push(MenuEntry::Button {
        id: ID_QUIT,
        text: "✕ 退出".into(),
    });
    v
}

fn activate_text(state: &UiState) -> &'static str {
    match &state.status {
        Status::Ok(s) if s.needs_activation() => "⚡\u{FE0E} 激活 5 小时额度（当前未激活）",
        _ => "⚡\u{FE0E} 激活额度（发送 \"1\"）",
    }
}

/// 重置卡菜单项：有可用卡 → 每种一张「点击使用」按钮；无卡/拿不到余额 → 官网入口兜底
fn push_reset_entries(v: &mut Vec<MenuEntry>, s: &QuotaSnapshot, domestic: bool) {
    let mut rows: Vec<MenuEntry> = Vec::new();
    match &s.resets {
        Some(r) => {
            for (week, label, id) in [
                (false, "5小时额度", ID_USE_RESET_5H),
                (true, "周额度", ID_USE_RESET_WEEK),
            ] {
                let n = r.available_count(week);
                if n == 0 {
                    continue;
                }
                let expire = r
                    .pick(week)
                    .map(|rec| fmt_expire(&rec.expire_time))
                    .unwrap_or_default();
                rows.push(MenuEntry::Button {
                    id,
                    text: format!("↩ 重置卡恢复{label}（×{n} · 最早 {expire} 过期）"),
                });
            }
            if rows.is_empty() {
                rows.push(MenuEntry::Button {
                    id: ID_RESET_SITE,
                    text: "↗ 重置卡已用完 · 官网管理".into(),
                });
            }
        }
        // 余额获取失败：仅国内站有此接口，避免国际版菜单出现死链接
        None if domestic => rows.push(MenuEntry::Button {
            id: ID_RESET_SITE,
            text: "↗ 管理重置卡（官网）".into(),
        }),
        None => {}
    }
    if !rows.is_empty() {
        v.push(MenuEntry::Separator);
        v.append(&mut rows);
    }
}

/// "2026-10-01 23:59:59" → "10-01 23:59"（异常格式原样返回）
pub(crate) fn fmt_expire(s: &str) -> &str {
    if s.len() >= 16 && s.as_bytes()[4] == b'-' {
        &s[5..16]
    } else {
        s
    }
}

/// 托盘显示文字：由配置模板渲染，busy 时加前缀
pub fn title_text(state: &UiState) -> String {
    let mut s = render_template(&state.cfg.tray_title, state);
    if state.busy.is_some() {
        s = format!("⏳\u{FE0E} {s}");
    }
    s
}

/// 悬停提示：(标题, 多行正文)
pub fn tooltip(state: &UiState) -> (String, Vec<String>) {
    match &state.status {
        Status::Loading => ("GLMeter".into(), vec!["加载中…".into()]),
        Status::NoKey => (
            "GLMeter".into(),
            vec![
                "未配置 API Key".into(),
                format!("配置文件: {}", state.cfg_path.display()),
            ],
        ),
        Status::Err(m) => ("GLMeter · 查询失败".into(), wrap(m, 40)),
        Status::Ok(s) => {
            let mut lines = Vec::new();
            for w in &s.windows {
                lines.push(format!(
                    "{} {} 剩余 {}",
                    w.label,
                    bar(100.0 - w.used_pct, 16),
                    pct(100.0 - w.used_pct)
                ));
                match w.next_reset {
                    Some(dt) => {
                        lines.push(format!("重置 {}（{}后）", fmt_reset(&dt), countdown(&dt)))
                    }
                    None => lines.push("未激活（菜单中可激活）".into()),
                }
            }
            if let Some(mcp) = &s.mcp {
                lines.push(format!(
                    "MCP 月额度 {} 剩余 {} 次",
                    bar(100.0 - mcp.used_pct, 16),
                    (mcp.total - mcp.used).max(0)
                ));
            }
            if let Some(b) = &state.busy {
                lines.push(format!("⏳\u{FE0E} {b}"));
            }
            lines.push(format!("更新于 {}", s.fetched_at.format("%H:%M:%S")));
            (format!("GLMeter · {} 套餐", level_text(s)), lines)
        }
    }
}

/// 把 {var} 占位符替换为实际值
pub fn render_template(tpl: &str, state: &UiState) -> String {
    let mut out = tpl.to_string();
    for (k, v) in template_vars(state) {
        out = out.replace(&format!("{{{k}}}"), &v);
    }
    out
}

fn template_vars(state: &UiState) -> Vec<(&'static str, String)> {
    const NA: &str = "—";
    let mut vars: Vec<(&'static str, String)> = Vec::new();
    let mut push = |k: &'static str, v: String| vars.push((k, v));

    match &state.status {
        Status::Ok(s) => {
            push("level", level_text(s));
            if let Some(w) = s.five_hour() {
                push("5h_used", format!("{}", w.used_pct.round() as i64));
                push(
                    "5h_left",
                    format!("{}", (100.0 - w.used_pct).round() as i64),
                );
                push(
                    "5h_reset",
                    w.next_reset
                        .as_ref()
                        .map(fmt_reset)
                        .unwrap_or_else(|| "未激活".into()),
                );
                push(
                    "5h_countdown",
                    w.next_reset
                        .as_ref()
                        .map(countdown)
                        .unwrap_or_else(|| "未激活".into()),
                );
            } else {
                push("5h_used", NA.into());
                push("5h_left", NA.into());
                push("5h_reset", NA.into());
                push("5h_countdown", NA.into());
            }
            match s.windows.get(1) {
                Some(w) => {
                    push("weekly_used", format!("{}", w.used_pct.round() as i64));
                    push(
                        "weekly_left",
                        format!("{}", (100.0 - w.used_pct).round() as i64),
                    );
                }
                None => {
                    push("weekly_used", NA.into());
                    push("weekly_left", NA.into());
                }
            }
            match &s.mcp {
                Some(m) => {
                    push("mcp_used", format!("{}", m.used));
                    push("mcp_total", format!("{}", m.total));
                    push("mcp_left", format!("{}", (m.total - m.used).max(0)));
                }
                None => {
                    push("mcp_used", NA.into());
                    push("mcp_total", NA.into());
                    push("mcp_left", NA.into());
                }
            }
        }
        _ => {
            for k in [
                "level",
                "5h_used",
                "5h_left",
                "5h_reset",
                "5h_countdown",
                "weekly_used",
                "weekly_left",
                "mcp_used",
                "mcp_total",
                "mcp_left",
            ] {
                push(k, NA.into());
            }
        }
    }
    vars
}

fn level_text(s: &QuotaSnapshot) -> String {
    if s.level.is_empty() {
        return "…".into();
    }
    let mut c = s.level.chars();
    c.next()
        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

/// 下次重置时刻的短文案（"今天 00:26" / "明天 08:00" / "11-20 08:00"）。
/// 菜单、悬停提示与提醒文案共用，保证同一时刻表述一致
pub(crate) fn fmt_reset(dt: &DateTime<Local>) -> String {
    let now = Local::now();
    let hm = dt.format("%H:%M");
    match dt.date_naive() - now.date_naive() {
        d if d == Duration::zero() => format!("今天 {hm}"),
        d if d == Duration::days(1) => format!("明天 {hm}"),
        _ => dt.format("%m-%d %H:%M").to_string(),
    }
}

/// countdown 的兜底文案（重置时刻已过），notify 侧需据此判断要不要再套「…后」
pub(crate) const COUNTDOWN_SOON: &str = "即将重置";

/// 距下次重置的倒计时粗粒度文案（"2小时30分" / "45分" / "即将重置"）。
/// 与 fmt_reset 一样供菜单与提醒共用
pub(crate) fn countdown(to: &DateTime<Local>) -> String {
    let mins = (*to - Local::now()).num_minutes();
    if mins <= 0 {
        COUNTDOWN_SOON.into()
    } else if mins >= 60 {
        format!("{}小时{:02}分", mins / 60, mins % 60)
    } else {
        format!("{mins}分")
    }
}

fn pct(v: f64) -> String {
    format!("{}%", v.round() as i64)
}

/// Unicode 块字符进度条：bar(76.0, 12) => "█████████░░░"
fn bar(remaining_pct: f64, len: usize) -> String {
    let filled = ((remaining_pct.clamp(0.0, 100.0) / 100.0) * len as f64).round() as usize;
    let filled = filled.min(len);
    format!("{}{}", "█".repeat(filled), "░".repeat(len - filled))
}

fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for ch in text.chars() {
        cur.push(ch);
        if cur.chars().count() >= width {
            lines.push(cur.clone());
            cur.clear();
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    if lines.is_empty() {
        lines.push("(空)".into());
    }
    lines
}
