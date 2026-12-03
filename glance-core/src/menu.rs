use std::collections::HashMap;

use crate::money::format_cny;
use crate::summary::SummaryGlance;
use crate::tasks::TaskSnap;
use crate::url_base::ServerPreset;

#[derive(Debug, Clone, PartialEq)]
pub enum TaskSource {
    Engine(Vec<TaskSnap>),
    /// 旧服务端没有 `/api/desktop/tasks`。数量只来自 summary.pendingPurchases。
    FundFallback {
        pending_purchase_count: u32,
    },
    Unavailable,
}

#[derive(Debug, Clone, PartialEq)]
pub enum BarState {
    SignedOut,
    Syncing,
    Unavailable(TaskSource),
    LoggingOut,
    LogoutFailed,
    Ready {
        summary: SummaryGlance,
        tasks: TaskSource,
        /// 上一笔数字还在，但这轮刷新失败。不是未登录，也不改数字。
        stale: bool,
    },
}

pub const STALE_NOTE: &str = "摘要读取失败，正在自动重试";

#[derive(Debug, Clone, PartialEq)]
pub struct MenuEntry {
    pub id: String,
    pub label: String,
    pub enabled: bool,
    pub checked: bool,
    pub separator: bool,
}

impl MenuEntry {
    fn item(id: &str, label: impl Into<String>, enabled: bool) -> Self {
        Self {
            id: id.to_string(),
            label: label.into(),
            enabled,
            checked: false,
            separator: false,
        }
    }

    fn check(id: &str, label: impl Into<String>, checked: bool) -> Self {
        Self {
            id: id.to_string(),
            label: label.into(),
            enabled: true,
            checked,
            separator: false,
        }
    }

    fn sep() -> Self {
        Self {
            id: String::new(),
            label: String::new(),
            enabled: false,
            checked: false,
            separator: true,
        }
    }
}

pub fn tray_title(state: &BarState) -> String {
    match state {
        BarState::SignedOut => "请登录".into(),
        BarState::Syncing => "同步中".into(),
        BarState::LoggingOut => "正在退出".into(),
        BarState::LogoutFailed => "退出未完成".into(),
        BarState::Unavailable(_) => "暂无数据".into(),
        BarState::Ready { summary, stale, .. } => {
            if *stale {
                format!("旧 {}", summary.pnl_text)
            } else if summary.day_pnl.is_none() {
                "盈亏暂无".into()
            } else {
                format!("{}{}", summary.tray_prefix(), summary.pnl_text)
            }
        }
    }
}

pub fn tooltip(state: &BarState) -> String {
    match state {
        BarState::SignedOut => "请登录。左键查看概览。".to_string(),
        BarState::Syncing => "正在读取服务器上的今日盈亏。".to_string(),
        BarState::Unavailable(tasks) => format!("暂时没有读到财富摘要。\n{}", task_tooltip(tasks)),
        BarState::LoggingOut => "正在退出登录。".into(),
        BarState::LogoutFailed => "退出未完成。请检查网络后重试。".into(),
        BarState::Ready {
            summary,
            tasks,
            stale,
        } => {
            let net = format_cny(summary.net_worth).unwrap_or_else(|| "—".to_string());
            let investable = format_cny(summary.investable).unwrap_or_else(|| "—".to_string());
            let todo = task_tooltip(tasks);
            let mut lines = vec![
                format!(
                    "{} {}（{}）",
                    summary.pnl_label(),
                    summary.pnl_text,
                    summary.pct_text
                ),
                format!("净资产 {net}"),
                format!("可投资 {investable}"),
                todo,
                summary.valuation_note(),
            ];
            lines.extend(summary.quote_note());
            lines.extend(summary.sync_note());
            if *stale {
                lines.push(STALE_NOTE.into());
            }
            lines.join("\n")
        }
    }
}

fn task_tooltip(tasks: &TaskSource) -> String {
    match tasks {
        TaskSource::Engine(items) => {
            let total: u64 = items.iter().map(|item| u64::from(item.count)).sum();
            if total == 0 {
                "待办 没有待处理事项".to_string()
            } else {
                format!("待办 {total}")
            }
        }
        TaskSource::FundFallback {
            pending_purchase_count,
        } => {
            format!("待办 基金份额待确认 {pending_purchase_count}")
        }
        TaskSource::Unavailable => "待办暂时无法读取".to_string(),
    }
}

pub fn menu_entries(state: &BarState, preset: ServerPreset) -> Vec<MenuEntry> {
    let mut entries = Vec::new();
    match state {
        BarState::SignedOut => {
            entries.push(MenuEntry::item("info-state", "请在工作台中登录", false));
        }
        BarState::Syncing => {
            entries.push(MenuEntry::item("info-state", "正在同步", false));
        }
        BarState::Unavailable(tasks) => {
            entries.push(MenuEntry::item("info-state", "暂时没有读到财富摘要", false));
            add_task_entries(&mut entries, tasks);
        }
        BarState::LoggingOut => {
            entries.push(MenuEntry::item("info-state", "正在退出登录", false));
        }
        BarState::LogoutFailed => {
            entries.push(MenuEntry::item("info-state", "退出未完成，请重试", false));
        }
        BarState::Ready {
            summary,
            tasks,
            stale,
        } => {
            let net = format_cny(summary.net_worth).unwrap_or_else(|| "—".to_string());
            let investable = format_cny(summary.investable).unwrap_or_else(|| "—".to_string());
            entries.push(MenuEntry::item(
                "info-pnl",
                format!(
                    "{} {}（{}）",
                    summary.pnl_label(),
                    summary.pnl_text,
                    summary.pct_text
                ),
                false,
            ));
            if *stale {
                entries.push(MenuEntry::item("info-stale", STALE_NOTE, false));
            }
            entries.push(MenuEntry::item("info-net", format!("净资产 {net}"), false));
            entries.push(MenuEntry::item(
                "info-investable",
                format!("可投资 {investable}"),
                false,
            ));
            entries.push(MenuEntry::item(
                "info-valuation",
                summary.valuation_note(),
                false,
            ));
            for (id, note) in [
                ("info-quote", summary.quote_note()),
                ("info-sync", summary.sync_note()),
            ] {
                if let Some(note) = note {
                    entries.push(MenuEntry::item(id, note, false));
                }
            }
            entries.push(MenuEntry::sep());
            add_task_entries(&mut entries, tasks);
        }
    }
    entries.push(MenuEntry::sep());
    entries.push(MenuEntry::item("open", "打开工作台", true));
    if matches!(state, BarState::Ready { .. }) {
        entries.push(MenuEntry::item("daily-report", "生成投资日报", true));
        entries
            .extend(crate::OVERVIEW_LINKS.map(|link| MenuEntry::item(link.id, link.label, true)));
    }
    if matches!(
        state,
        BarState::Ready { .. } | BarState::Unavailable(_) | BarState::Syncing
    ) {
        entries.push(MenuEntry::item("refresh", "立即刷新", true));
    }
    entries.push(MenuEntry::sep());
    entries.push(MenuEntry::check(
        "server-prod",
        "生产服务器",
        preset == ServerPreset::Production,
    ));
    entries.push(MenuEntry::check(
        "server-local",
        "本机开发 localhost:3000",
        preset == ServerPreset::Local,
    ));
    entries.push(MenuEntry::sep());
    if !matches!(state, BarState::SignedOut | BarState::LoggingOut) {
        entries.push(MenuEntry::item("logout", "退出登录", true));
    }
    entries.push(MenuEntry::item("quit", "退出", true));
    entries
}

fn add_task_entries(entries: &mut Vec<MenuEntry>, tasks: &TaskSource) {
    match tasks {
        TaskSource::Engine(items) if items.is_empty() => {
            entries.push(MenuEntry::item("info-tasks", "没有待处理事项", false));
        }
        TaskSource::Engine(items) => {
            for item in items {
                entries.push(MenuEntry::item(
                    &format!("task:{}", item.key),
                    item.title.clone(),
                    true,
                ));
            }
        }
        TaskSource::FundFallback {
            pending_purchase_count,
        } => {
            if *pending_purchase_count == 0 {
                entries.push(MenuEntry::item("info-tasks", "暂无待确认申购", false));
            } else {
                entries.push(MenuEntry::item(
                    "task:FUND_CONFIRMATION",
                    format!("{pending_purchase_count} 笔基金份额待确认"),
                    true,
                ));
            }
            entries.push(MenuEntry::item(
                "info-fallback",
                "定投与账户对账待服务端更新后显示",
                false,
            ));
        }
        TaskSource::Unavailable => {
            entries.push(MenuEntry::item("info-tasks", "待办暂时无法读取", false));
        }
    }
}

/// 第一次看到待办会提醒一次；之后只在新增或数量增加时提醒。读取失败不改基线。
pub fn notifications_due(
    previous: Option<&[TaskSnap]>,
    tasks: &TaskSource,
) -> Option<Vec<TaskSnap>> {
    let current = snaps_of(tasks)?;
    let due = if let Some(previous) = previous {
        let counts: HashMap<&str, u32> = previous
            .iter()
            .map(|item| (item.key.as_str(), item.count))
            .collect();
        current
            .into_iter()
            .filter(|item| item.count > counts.get(item.key.as_str()).copied().unwrap_or(0))
            .collect()
    } else {
        current.into_iter().filter(|item| item.count > 0).collect()
    };
    Some(due)
}

pub fn baseline_after(tasks: &TaskSource) -> Option<Vec<TaskSnap>> {
    snaps_of(tasks)
}

fn snaps_of(tasks: &TaskSource) -> Option<Vec<TaskSnap>> {
    match tasks {
        TaskSource::Unavailable => None,
        TaskSource::Engine(items) => Some(items.clone()),
        TaskSource::FundFallback {
            pending_purchase_count,
        } => Some(fund_fallback(*pending_purchase_count)),
    }
}

fn fund_fallback(count: u32) -> Vec<TaskSnap> {
    if count == 0 {
        return Vec::new();
    }
    vec![TaskSnap {
        key: "FUND_CONFIRMATION".to_string(),
        count,
        title: format!("{count} 笔基金份额待确认"),
        href: "/fund-confirmations".to_string(),
    }]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::money::Tone;
    use crate::summary::SummaryGlance;

    fn summary() -> SummaryGlance {
        SummaryGlance {
            day_pnl: Some(12.0),
            day_pct: Some(0.3),
            net_worth: 100.0,
            investable: 80.0,
            updated_at: Some("15:04".to_string()),
            pending_purchase_count: Some(1),
            scope: None,
            valuation: None,
            tone: Some(Tone::Up),
            pnl_text: "+12.00".to_string(),
            pct_text: "+0.30%".to_string(),
        }
    }

    fn task(key: &str, count: u32) -> TaskSnap {
        TaskSnap {
            key: key.to_string(),
            count,
            title: format!("{count} {key}"),
            href: match key {
                "FUND_CONFIRMATION" => "/fund-confirmations",
                "INVESTMENT_PLAN" => "/investment-plans",
                _ => "/reconciliation",
            }
            .to_string(),
        }
    }

    #[test]
    fn signed_out_status_is_not_a_number() {
        assert_eq!(tray_title(&BarState::SignedOut), "请登录");
        assert!(tooltip(&BarState::SignedOut).contains("请登录"));
        let labels: Vec<_> = menu_entries(&BarState::SignedOut, ServerPreset::Production)
            .into_iter()
            .map(|entry| entry.label)
            .collect();
        assert!(labels.iter().any(|label| label == "请在工作台中登录"));
        assert!(labels.iter().any(|label| label == "打开工作台"));
        assert!(!labels.iter().any(|label| label == "立即刷新"));
        assert!(!labels
            .iter()
            .any(|label| label == "看盘" || label == "投资表现"));
        assert!(!labels
            .iter()
            .any(|label| label.contains('¥') || label.contains('+')));
    }

    #[test]
    fn ready_menu_uses_server_numbers_and_task_titles() {
        let state = BarState::Ready {
            summary: summary(),
            tasks: TaskSource::Engine(vec![task("FUND_CONFIRMATION", 2)]),
            stale: false,
        };
        let entries = menu_entries(&state, ServerPreset::Local);
        assert!(entries
            .iter()
            .any(|entry| entry.label == "今日盈亏 +12.00（+0.30%）"));
        assert!(entries.iter().any(|entry| entry.label == "净资产 ¥100.00"));
        assert!(entries.iter().any(|entry| entry.label == "可投资 ¥80.00"));
        assert!(entries
            .iter()
            .any(|entry| entry.id == "task:FUND_CONFIRMATION" && entry.enabled));
        assert!(entries
            .iter()
            .any(|entry| entry.id == "server-local" && entry.checked));
        assert!(entries
            .iter()
            .any(|entry| entry.id == "open" && entry.label == "打开工作台" && entry.enabled));
        assert!(entries
            .iter()
            .any(|entry| entry.id == "refresh" && entry.label == "立即刷新" && entry.enabled));
        for link in crate::OVERVIEW_LINKS {
            assert!(entries
                .iter()
                .any(|entry| entry.id == link.id && entry.label == link.label && entry.enabled));
        }
        assert!(tooltip(&state).contains("待办 2"));
    }

    #[test]
    fn fallback_does_not_invent_plan_or_reconciliation_counts() {
        let state = BarState::Ready {
            summary: summary(),
            tasks: TaskSource::FundFallback {
                pending_purchase_count: 2,
            },
            stale: false,
        };
        let labels: Vec<_> = menu_entries(&state, ServerPreset::Production)
            .into_iter()
            .map(|entry| entry.label)
            .collect();
        assert!(labels.iter().any(|label| label == "2 笔基金份额待确认"));
        assert!(labels.iter().any(|label| label.contains("待服务端更新")));
        assert!(!labels
            .iter()
            .any(|label| label.contains("定投节点") || label.contains("账户本月")));
    }

    #[test]
    fn notifications_follow_new_and_increased_counts_only() {
        let first = TaskSource::Engine(vec![task("FUND_CONFIRMATION", 1)]);
        let due = notifications_due(None, &first).unwrap();
        assert_eq!(due.len(), 1);
        let baseline = baseline_after(&first).unwrap();
        assert!(notifications_due(Some(&baseline), &first)
            .unwrap()
            .is_empty());
        let increased = TaskSource::Engine(vec![
            task("FUND_CONFIRMATION", 2),
            task("INVESTMENT_PLAN", 1),
        ]);
        let due = notifications_due(Some(&baseline), &increased).unwrap();
        assert_eq!(
            due.iter().map(|item| item.key.as_str()).collect::<Vec<_>>(),
            vec!["FUND_CONFIRMATION", "INVESTMENT_PLAN"]
        );
        let decreased = TaskSource::Engine(vec![task("FUND_CONFIRMATION", 1)]);
        assert!(
            notifications_due(Some(&baseline_after(&increased).unwrap()), &decreased)
                .unwrap()
                .is_empty()
        );
        assert!(notifications_due(Some(&baseline), &TaskSource::Unavailable).is_none());
    }

    #[test]
    fn tray_title_stays_visible_for_login_and_pnl() {
        let signed_out = tray_title(&BarState::SignedOut);
        assert_eq!(signed_out, "请登录");

        let ready = BarState::Ready {
            summary: summary(),
            tasks: TaskSource::Unavailable,
            stale: false,
        };
        assert_eq!(tray_title(&ready), "+12.00");

        for state in [
            BarState::SignedOut,
            BarState::Syncing,
            BarState::Unavailable(TaskSource::Unavailable),
            ready,
        ] {
            assert!(!tray_title(&state).trim().is_empty());
        }
    }

    #[test]
    fn incomplete_valuation_shows_only_the_amount_in_the_status_item() {
        let summary = crate::parse_summary(
            r#"{
            "ok":true,
            "scope":{"userId":"user","familyId":"family"},
            "netWorth":{"netWorth":100,"investable":80,"dayPnl":-12345.67,"dayPct":-2.9},
            "valuation":{"syncedAt":"2026-11-20T05:00:00Z","status":"PARTIAL","coveragePct":33.7}
        }"#,
        )
        .unwrap();
        let state = BarState::Ready {
            summary,
            tasks: TaskSource::Unavailable,
            stale: false,
        };
        assert_eq!(tray_title(&state), "-12,345.67");
        assert!(tooltip(&state).contains("估值不完整 · 行情覆盖 33.7%"));
    }

    #[test]
    fn stale_ready_keeps_the_last_numbers() {
        let state = BarState::Ready {
            summary: summary(),
            tasks: TaskSource::Unavailable,
            stale: true,
        };
        assert_eq!(tray_title(&state), "旧 +12.00");
        let labels: Vec<_> = menu_entries(&state, ServerPreset::Production)
            .into_iter()
            .map(|entry| entry.label)
            .collect();
        assert!(labels
            .iter()
            .any(|label| label == "今日盈亏 +12.00（+0.30%）"));
        assert!(labels.iter().any(|label| label == "净资产 ¥100.00"));
        assert!(labels.iter().any(|label| label == STALE_NOTE));
        assert!(tooltip(&state).contains(STALE_NOTE));
        assert!(!labels.iter().any(|label| label.contains("0 笔")));
    }
}
