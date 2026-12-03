use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HouseholdScope {
    pub user_id: String,
    pub family_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
enum ValuationStatus {
    Live,
    Estimated,
    Settled,
    Partial,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Valuation {
    as_of_date: Option<NaiveDate>,
    quote_as_of: Option<DateTime<Utc>>,
    synced_at: DateTime<Utc>,
    status: ValuationStatus,
    coverage_pct: Option<f64>,
}

use crate::money::{format_percent, format_signed_amount, Tone};

/// `GET /api/desktop/glance` 里菜单栏会用到的字段。`dayPct` 为百分数（`1` = `1%`）。
/// 没有的字段保持空，不补零。旧服务端可回落到不含 scope / valuation 的 `/api/mobile/summary`。
#[derive(Debug, Clone, PartialEq)]
pub struct SummaryGlance {
    pub day_pnl: Option<f64>,
    pub day_pct: Option<f64>,
    pub net_worth: f64,
    pub investable: f64,
    pub updated_at: Option<String>,
    pub pending_purchase_count: Option<u32>,
    pub tone: Option<Tone>,
    pub scope: Option<HouseholdScope>,
    pub valuation: Option<Valuation>,
    pub pnl_text: String,
    pub pct_text: String,
}

#[derive(Debug, Deserialize)]
struct SummaryBody {
    ok: Option<bool>,
    scope: Option<HouseholdScope>,
    valuation: Option<Valuation>,
    #[serde(rename = "netWorth")]
    net_worth: Option<NetWorthBody>,
    #[serde(rename = "pendingPurchases")]
    pending_purchases: Option<Vec<serde_json::Value>>,
}

#[derive(Debug, Deserialize)]
struct NetWorthBody {
    #[serde(rename = "netWorth")]
    net_worth: Option<f64>,
    investable: Option<f64>,
    #[serde(rename = "dayPnl")]
    day_pnl: Option<f64>,
    #[serde(rename = "dayPct")]
    day_pct: Option<f64>,
    #[serde(rename = "updatedAt")]
    updated_at: Option<String>,
}

pub fn parse_summary(body: &str) -> Result<SummaryGlance, &'static str> {
    let parsed: SummaryBody = serde_json::from_str(body).map_err(|_| "总览响应无法解析")?;
    if parsed.ok != Some(true) {
        return Err("总览响应被拒绝");
    }
    let net = parsed.net_worth.ok_or("总览缺少净资产")?;
    let day_pnl = net.day_pnl.filter(|v| v.is_finite());
    let day_pct = net.day_pct.filter(|v| v.is_finite());
    if parsed.valuation.is_none() && (day_pnl.is_none() || day_pct.is_none()) {
        return Err("旧版总览缺少今日盈亏");
    }
    if parsed.scope.is_some() != parsed.valuation.is_some() {
        return Err("桌面摘要缺少家庭或估值状态");
    }
    let net_worth = finite(net.net_worth, "总览缺少净资产")?;
    let investable = finite(net.investable, "总览缺少可投资资产")?;
    let tone = day_pnl.and_then(crate::money::tone_of);
    let pnl_text = day_pnl
        .and_then(format_signed_amount)
        .unwrap_or_else(|| "—".into());
    let pct_text = day_pct
        .and_then(format_percent)
        .unwrap_or_else(|| "—".into());
    let updated_at = net.updated_at.and_then(clean_stamp);
    let pending_purchase_count = parsed
        .pending_purchases
        .map(|items| u32::try_from(items.len()).unwrap_or(u32::MAX));
    Ok(SummaryGlance {
        day_pnl,
        day_pct,
        net_worth,
        investable,
        updated_at,
        pending_purchase_count,
        scope: parsed.scope,
        valuation: parsed.valuation,
        tone,
        pnl_text,
        pct_text,
    })
}

impl SummaryGlance {
    pub fn pnl_label(&self) -> String {
        match &self.valuation {
            Some(valuation) => valuation
                .as_of_date
                .map(|date| format!("{} 盈亏", date.format("%m-%d")))
                .unwrap_or_else(|| "组合盈亏".into()),
            None => "今日盈亏".into(),
        }
    }

    pub fn valuation_note(&self) -> String {
        let Some(v) = &self.valuation else {
            return "估值状态未提供".into();
        };
        let status = match v.status {
            ValuationStatus::Live => "实时估值",
            ValuationStatus::Estimated => "估算",
            ValuationStatus::Settled => "已结算",
            ValuationStatus::Partial => "估值不完整",
            ValuationStatus::Unavailable => "估值不可用",
        };
        match v.coverage_pct.filter(|v| (0.0..=100.0).contains(v)) {
            Some(coverage) => format!("{status} · 行情覆盖 {coverage:.1}%"),
            None => status.into(),
        }
    }

    pub fn quote_note(&self) -> Option<String> {
        let stamp = self.valuation.as_ref()?.quote_as_of?;
        let shanghai = stamp.with_timezone(&chrono::FixedOffset::east_opt(8 * 3600)?);
        Some(format!(
            "行情截至 {}（北京）",
            shanghai.format("%m-%d %H:%M")
        ))
    }

    pub fn sync_note(&self) -> Option<String> {
        if let Some(v) = &self.valuation {
            let shanghai = v
                .synced_at
                .with_timezone(&chrono::FixedOffset::east_opt(8 * 3600)?);
            return Some(format!("同步于 {}（北京）", shanghai.format("%m-%d %H:%M")));
        }
        self.updated_at
            .as_ref()
            .map(|stamp| format!("接口返回于 {stamp}"))
    }

    pub(crate) fn tray_prefix(&self) -> &'static str {
        match self.valuation.as_ref().map(|v| v.status) {
            Some(ValuationStatus::Estimated) => "≈",
            Some(ValuationStatus::Unavailable) => "估值未知 ",
            _ => "",
        }
    }
}

fn finite(value: Option<f64>, missing: &'static str) -> Result<f64, &'static str> {
    match value {
        Some(value) if value.is_finite() => Ok(value),
        Some(_) => Err("总览数字无效"),
        None => Err(missing),
    }
}

fn clean_stamp(value: String) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > 16 || trimmed.chars().any(|ch| ch.is_control()) {
        None
    } else {
        Some(trimmed.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_production_summary_fields_without_inventing_todos() {
        let glance = parse_summary(
            r#"{"ok":true,"netWorth":{"netWorth":10,"investable":8,"dayPnl":-1.2,"dayPct":-0.4,"updatedAt":"15:04"},"pendingPurchases":[{},{}]}"#,
        )
        .unwrap();
        assert_eq!(glance.day_pnl, Some(-1.2));
        assert_eq!(glance.net_worth, 10.0);
        assert_eq!(glance.investable, 8.0);
        assert_eq!(glance.pnl_text, "-1.20");
        assert_eq!(glance.pending_purchase_count, Some(2));
        assert_eq!(glance.tone, Some(Tone::Down));
    }

    #[test]
    fn missing_purchase_list_is_not_zero() {
        let glance = parse_summary(
            r#"{"ok":true,"netWorth":{"netWorth":1,"investable":1,"dayPnl":0,"dayPct":0}}"#,
        )
        .unwrap();
        assert_eq!(glance.pending_purchase_count, None);
        assert_eq!(glance.tone, Some(Tone::Up));
    }

    #[test]
    fn reads_valuation_evidence_without_converting_missing_pnl_to_zero() {
        let summary = parse_summary(
            r#"{
            "ok":true,
            "scope":{"userId":"user","familyId":"family"},
            "netWorth":{"netWorth":10,"investable":8,"dayPnl":null,"dayPct":null},
            "valuation":{"asOfDate":"2026-11-20","quoteAsOf":"2026-11-20T05:04:00Z",
                "syncedAt":"2026-11-20T06:01:00Z","status":"PARTIAL","coveragePct":60.5}
        }"#,
        )
        .unwrap();
        assert_eq!(summary.scope.as_ref().unwrap().family_id, "family");
        assert_eq!(summary.pnl_text, "—");
        assert_eq!(summary.tone, None);
        assert_eq!(summary.pnl_label(), "11-20 盈亏");
        assert_eq!(summary.valuation_note(), "估值不完整 · 行情覆盖 60.5%");
        assert_eq!(
            summary.quote_note().as_deref(),
            Some("行情截至 11-20 13:04（北京）")
        );
        assert_eq!(
            summary.sync_note().as_deref(),
            Some("同步于 11-20 14:01（北京）")
        );
    }

    #[test]
    fn current_glance_uses_percent_points_and_ignores_family_name() {
        let summary = parse_summary(
            r#"{
            "ok":true,
            "scope":{"userId":"user","familyId":"family","familyName":"华"},
            "netWorth":{"netWorth":10,"investable":8,"dayPnl":1.5,"dayPct":1.25},
            "valuation":{"asOfDate":"2026-12-02","quoteAsOf":null,"syncedAt":"2026-12-02T07:00:00Z","status":"ESTIMATED","coveragePct":100}
        }"#,
        )
        .unwrap();
        assert_eq!(summary.scope.as_ref().unwrap().family_id, "family");
        assert_eq!(summary.pnl_text, "+1.50");
        assert_eq!(summary.pct_text, "+1.25%");
        assert_eq!(summary.pnl_label(), "12-02 盈亏");
    }

    #[test]
    fn rejects_failed_and_non_finite_payloads() {
        assert!(parse_summary(r#"{"ok":false}"#).is_err());
        assert!(parse_summary(
            r#"{"ok":true,"netWorth":{"netWorth":1,"investable":1,"dayPnl":null,"dayPct":0}}"#
        )
        .is_err());
    }
}
