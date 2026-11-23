use glance_core::{
    automatic_poll_delay_now, baseline_after, classify_read_failure, notification_id,
    notifications_due, page_url, parse_summary, parse_task_response, BarState, HouseholdScope,
    ReadFailure, SummaryGlance, TaskSnap, TaskSource,
};
use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;
use tokio::sync::{mpsc::Receiver, oneshot};

use std::time::Duration;

use crate::session::{self, SessionState};
use crate::{tray, AppState, ReminderBaseline};

enum Fetch<T> {
    Data(T),
    Unsupported,
    Unavailable,
    SignedOut,
}

#[derive(Debug, PartialEq, Eq)]
enum RefreshOutcome {
    Updated,
    Retry,
    Idle,
}

fn retry_delay(failures: u32) -> Option<Duration> {
    let seconds = match failures {
        0 => return None,
        1 => 5,
        2 => 15,
        3 => 30,
        _ => 60,
    };
    Some(Duration::from_secs(seconds))
}

pub fn spawn_poll(app: AppHandle, mut poll_rx: Receiver<()>) {
    tauri::async_runtime::spawn(async move {
        let mut failures = 0u32;
        loop {
            failures = match poll_once(&app).await {
                RefreshOutcome::Retry => failures.saturating_add(1),
                RefreshOutcome::Updated | RefreshOutcome::Idle => 0,
            };
            let delay = retry_delay(failures).unwrap_or_else(automatic_poll_delay_now);
            tokio::select! {
                _ = tokio::time::sleep(delay) => {}
                trigger = poll_rx.recv() => if trigger.is_none() { break; },
            }
        }
    });
}

async fn poll_once(app: &AppHandle) -> RefreshOutcome {
    let state = app.state::<AppState>();
    let (generation, base, token) = {
        let session = state.session.lock().unwrap_or_else(|err| err.into_inner());
        if session.logging_out || session.logout_failed {
            return RefreshOutcome::Idle;
        }
        let Some(token) = &session.token else {
            return RefreshOutcome::Idle;
        };
        (session.generation, session.base_url.clone(), token.clone())
    };
    let (summary, tasks) = tokio::join!(
        load_summary(&state.http, &base, &token),
        fetch_json(
            &state.http,
            &base,
            &token,
            "/api/desktop/tasks",
            parse_task_response
        ),
    );

    let handle = app.clone();
    let (outcome_tx, outcome_rx) = oneshot::channel();
    let _ = app.run_on_main_thread(move || {
        let outcome = apply_refresh(&handle, generation, summary, tasks);
        let _ = outcome_tx.send(outcome);
    });
    outcome_rx.await.unwrap_or(RefreshOutcome::Idle)
}

async fn fetch_json<T>(
    client: &reqwest::Client,
    base: &str,
    token: &str,
    path: &str,
    parse: impl FnOnce(&str) -> Result<T, &'static str>,
) -> Fetch<T> {
    let Ok(url) = page_url(base, path) else {
        return Fetch::Unavailable;
    };
    let Ok(response) = client
        .get(url)
        .bearer_auth(token)
        .header("accept", "application/json")
        .send()
        .await
    else {
        return Fetch::Unavailable;
    };
    let status = response.status();
    if status.is_success() {
        return match response
            .text()
            .await
            .ok()
            .and_then(|body| parse(&body).ok())
        {
            Some(value) => Fetch::Data(value),
            None => Fetch::Unavailable,
        };
    }
    let code = status.as_u16();
    let body = if code == 503 {
        response.text().await.unwrap_or_default()
    } else {
        String::new()
    };
    if matches!(classify_read_failure(code, &body), ReadFailure::SignedOut) {
        Fetch::SignedOut
    } else if matches!(code, 404 | 501) {
        Fetch::Unsupported
    } else {
        Fetch::Unavailable
    }
}

async fn load_summary(client: &reqwest::Client, base: &str, token: &str) -> Fetch<SummaryGlance> {
    let result = fetch_json(client, base, token, "/api/desktop/glance", |body| {
        let summary = parse_summary(body)?;
        if summary.scope.is_none() {
            return Err("桌面摘要缺少家庭上下文");
        }
        Ok(summary)
    })
    .await;
    if matches!(result, Fetch::Unsupported) {
        fetch_json(client, base, token, "/api/mobile/summary", parse_summary).await
    } else {
        result
    }
}

fn apply_refresh(
    app: &AppHandle,
    generation: u64,
    summary: Fetch<SummaryGlance>,
    tasks: Fetch<(Option<HouseholdScope>, Vec<TaskSnap>)>,
) -> RefreshOutcome {
    let state = app.state::<AppState>();
    let mut session = state.session.lock().unwrap_or_else(|err| err.into_inner());
    if generation != session.generation || session.logging_out || session.logout_failed {
        return RefreshOutcome::Idle;
    }
    if matches!(summary, Fetch::SignedOut) || matches!(tasks, Fetch::SignedOut) {
        let base = session.base_url.clone();
        session::clear(&state, &mut session);
        drop(session);
        tray::apply(app);
        if let (Some(window), Ok(url)) = (app.get_webview_window("main"), url::Url::parse(&base)) {
            let _ = window.navigate(url);
        }
        return RefreshOutcome::Idle;
    }

    let summary = if let Fetch::Data(summary) = summary {
        Some(summary)
    } else {
        None
    };
    let summary_scope = summary.as_ref().and_then(|summary| summary.scope.as_ref());
    let (task_scope, source) = match tasks {
        Fetch::Data((scope, tasks)) => (scope, TaskSource::Engine(tasks)),
        Fetch::Unsupported => {
            let pending = summary
                .as_ref()
                .and_then(|summary| summary.pending_purchase_count);
            (
                None,
                pending.map_or(TaskSource::Unavailable, |pending_purchase_count| {
                    TaskSource::FundFallback {
                        pending_purchase_count,
                    }
                }),
            )
        }
        _ => (None, TaskSource::Unavailable),
    };
    let scope = summary_scope.or(task_scope.as_ref());
    let scope_conflict = summary_scope
        .zip(task_scope.as_ref())
        .is_some_and(|(a, b)| a != b);
    let unexpected_family = scope
        .zip(session.expected_family.as_ref())
        .is_some_and(|(scope, expected)| &scope.family_id != expected);
    if scope_conflict || unexpected_family {
        session::set_bar(&state, BarState::Syncing);
        drop(session);
        tray::apply(app);
        return RefreshOutcome::Retry;
    }

    let previous = state
        .bar
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .clone();
    let scope = scope.cloned();
    let scope_changed = scope
        .as_ref()
        .is_some_and(|scope| session.scope.as_ref() != Some(scope));
    let source = if scope.is_some() && task_scope.is_none() {
        TaskSource::Unavailable
    } else {
        source
    };
    let outcome = if summary.is_some() {
        RefreshOutcome::Updated
    } else {
        RefreshOutcome::Retry
    };
    let bar = match summary {
        Some(summary) => BarState::Ready {
            summary,
            tasks: source.clone(),
            stale: false,
        },
        None => match previous {
            BarState::Ready { summary, .. } if !scope_changed => BarState::Ready {
                summary,
                tasks: source.clone(),
                stale: true,
            },
            _ => BarState::Unavailable(source.clone()),
        },
    };
    if let Some(scope) = scope {
        session.scope = Some(scope);
        session.expected_family = None;
    }
    let (due, changed) = reminders(&state, &mut session, &source, task_scope.as_ref());
    let base = session.base_url.clone();
    session::set_bar(&state, bar);
    drop(session);

    for task in due {
        let _ = app
            .notification()
            .builder()
            .id(notification_id(&task.key))
            .title("家庭财富终端")
            .body(&task.title)
            .extra("href", &task.href)
            .extra("base", &base)
            .extra("scope", task_scope.as_ref())
            .extra("generation", generation)
            .show();
    }
    if changed {
        crate::save_config(app);
    }
    tray::apply(app);
    outcome
}

fn reminders(
    state: &AppState,
    session: &mut SessionState,
    source: &TaskSource,
    scope: Option<&HouseholdScope>,
) -> (Vec<TaskSnap>, bool) {
    let Some(next) = baseline_after(source) else {
        return (Vec::new(), false);
    };
    let Some(scope) = scope else {
        let due = notifications_due(session.legacy_baseline.as_deref(), source).unwrap_or_default();
        session.legacy_baseline = Some(next);
        return (due, false);
    };
    let mut baselines = state
        .baselines
        .lock()
        .unwrap_or_else(|err| err.into_inner());
    if let Some(baseline) = baselines
        .iter_mut()
        .find(|b| b.base_url == session.base_url && &b.scope == scope)
    {
        let due = notifications_due(Some(&baseline.tasks), source).unwrap_or_default();
        let changed = baseline.tasks != next;
        baseline.tasks = next;
        return (due, changed);
    }
    let due = notifications_due(None, source).unwrap_or_default();
    baselines.push(ReminderBaseline {
        base_url: session.base_url.clone(),
        scope: scope.clone(),
        tasks: next,
    });
    (due, true)
}

#[cfg(test)]
mod tests {
    use super::retry_delay;
    use std::time::Duration;

    #[test]
    fn failures_retry_quickly_even_when_markets_are_closed() {
        assert_eq!(retry_delay(0), None);
        for (failures, seconds) in [(1, 5), (2, 15), (3, 30), (4, 60), (100, 60)] {
            assert_eq!(retry_delay(failures), Some(Duration::from_secs(seconds)));
        }
    }
}
