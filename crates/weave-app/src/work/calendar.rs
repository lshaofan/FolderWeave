//! F03 本地日历与提醒及 F04 驻留与后台策略（Q89、Q90）。
//!
//! - 全新安装默认关闭自启、托盘驻留、后台监听、定时任务与后台提醒，默认开启启动时汇总错过提醒。
//! - 完全退出后立即停止全部后台任务，不留残留。
//! - 纯本地日历事件、跨日与重复事件提醒严格去重、本地节假日与调休包叠加、RFC 5545 ICS 离线导入导出。
//! - 绝不接入在线日历或主动联网。

use crate::project::ProjectError;
use crate::work::date_util::{
    add_months_utc, epoch_ms_to_ymd_hms, format_ics_date, format_ics_datetime_utc, format_ymd,
    parse_ymd, parse_ymd_compact, ymd_hms_to_epoch_ms, ymd_to_epoch_ms, MS_PER_DAY, MS_PER_MINUTE,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use uuid::Uuid;

pub const CALENDAR_SETTINGS_VERSION: u32 = 1;
const MAX_EXPANSION_ITERATIONS: u32 = 4096;

fn is_false(v: &bool) -> bool {
    !*v
}

/// F03/F04 日历与后台驻留策略配置（严格对齐 `tests/templates-work-v1.json#calendarSettings`）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarSettings {
    pub version: u32,
    pub background_enabled: bool,
    pub tray_resident: bool,
    pub auto_start: bool,
    pub missed_summary_on_launch: bool,
    /// F04 细分：后台监听（默认关闭）。
    #[serde(default, skip_serializing_if = "is_false")]
    pub background_watcher: bool,
    /// F04 细分：定时任务（默认关闭）。
    #[serde(default, skip_serializing_if = "is_false")]
    pub scheduled_tasks: bool,
    /// F04 细分：后台提醒（默认关闭）。
    #[serde(default, skip_serializing_if = "is_false")]
    pub background_reminders: bool,
}

impl Default for CalendarSettings {
    fn default() -> Self {
        Self {
            version: CALENDAR_SETTINGS_VERSION,
            background_enabled: false,
            tray_resident: false,
            auto_start: false,
            missed_summary_on_launch: true,
            background_watcher: false,
            scheduled_tasks: false,
            background_reminders: false,
        }
    }
}

/// 关闭主窗口时的动作区分（F04 / Q90）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WindowCloseAction {
    HideToTray,
    QuitApplication,
}

/// 运行期后台任务状态，确保“关窗”与“完全退出”明确区分且完全退出无残留任务。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundRuntime {
    pub in_tray: bool,
    pub watcher_running: bool,
    pub scheduler_running: bool,
    pub reminder_worker_running: bool,
}

impl BackgroundRuntime {
    /// 按用户显式配置启动允许的后台任务。
    pub fn apply_settings(&mut self, settings: &CalendarSettings) {
        if !settings.background_enabled {
            self.watcher_running = false;
            self.scheduler_running = false;
            self.reminder_worker_running = false;
        } else {
            self.watcher_running = settings.background_watcher;
            self.scheduler_running = settings.scheduled_tasks;
            self.reminder_worker_running = settings.background_reminders;
        }
        if !settings.tray_resident {
            self.in_tray = false;
        }
    }

    /// 处理关闭主窗口：驻留开启则隐藏到托盘/菜单栏，否则触发完全退出并清空任务。
    pub fn handle_window_close(&mut self, settings: &CalendarSettings) -> WindowCloseAction {
        if settings.tray_resident {
            self.in_tray = true;
            WindowCloseAction::HideToTray
        } else {
            self.full_quit();
            WindowCloseAction::QuitApplication
        }
    }

    /// 完全退出应用：无条件停止全部后台任务与驻留，确保零残留。
    pub fn full_quit(&mut self) {
        self.in_tray = false;
        self.watcher_running = false;
        self.scheduler_running = false;
        self.reminder_worker_running = false;
    }

    pub fn has_active_tasks(&self) -> bool {
        self.in_tray
            || self.watcher_running
            || self.scheduler_running
            || self.reminder_worker_running
    }
}

impl CalendarSettings {
    pub fn on_window_close(&self) -> WindowCloseAction {
        if self.tray_resident {
            WindowCloseAction::HideToTray
        } else {
            WindowCloseAction::QuitApplication
        }
    }
}

/// 重复规则（每日 / 每周 / 每月）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "frequency", rename_all = "camelCase")]
pub enum RecurrenceRule {
    #[default]
    None,
    Daily {
        interval: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        count: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        until_date: Option<String>,
    },
    Weekly {
        interval: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        count: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        until_date: Option<String>,
    },
    Monthly {
        interval: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        count: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        until_date: Option<String>,
    },
}

/// 日历事件来源分类（Q89 / F08）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CalendarEventSource {
    #[default]
    Manual,
    WorkItem,
    ProjectDeadline,
    ReviewDeadline,
    DocumentValidity,
}

/// 本地日历事件。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarEvent {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub all_day: bool,
    pub start_ms: u64,
    pub end_ms: u64,
    #[serde(default)]
    pub recurrence: RecurrenceRule,
    #[serde(default)]
    pub remind_before_minutes: Vec<u32>,
    #[serde(default)]
    pub completed: bool,
    #[serde(default)]
    pub source: CalendarEventSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linked_id: Option<String>,
}

/// 展开后的单个事件实例。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EventOccurrence {
    pub event_id: String,
    pub title: String,
    pub occurrence_start_ms: u64,
    pub occurrence_end_ms: u64,
    /// 跨日与重复事件稳定唯一键：`"{event_id}@{occurrence_start_ms}"`。
    pub occurrence_key: String,
}

/// 触发的提醒条目。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReminderItem {
    pub delivery_key: String,
    pub event_id: String,
    pub title: String,
    pub occurrence_start_ms: u64,
    pub fire_at_ms: u64,
    pub remind_before_minutes: u32,
}

/// 启动时汇总的错过提醒。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MissedReminderSummary {
    pub last_closed_ms: u64,
    pub launched_at_ms: u64,
    pub items: Vec<ReminderItem>,
}

/// 日历视图筛选条件（Q89）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CalendarFilter {
    All,
    Today,
    NextSevenDays,
    Overdue,
    Completed,
}

/// 本地节假日与调休包条目类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HolidayKind {
    PublicHoliday,
    AdjustedWorkday,
    LunarFestival,
    Custom,
}

/// 单条节假日或调休记录。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HolidayEntry {
    pub date: String,
    pub name: String,
    pub kind: HolidayKind,
}

/// 本地离线节假日/调休包（不联网拉取）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HolidayPack {
    pub id: String,
    pub name: String,
    pub year: i32,
    pub entries: Vec<HolidayEntry>,
}

/// 叠加多个本地节假日与调休包，返回指定日期（`YYYY-MM-DD`）命中的所有标注。
pub fn overlay_holidays(
    date: &str,
    packs: &[HolidayPack],
) -> Result<Vec<HolidayEntry>, ProjectError> {
    parse_ymd(date)?;
    let mut matched = Vec::new();
    for pack in packs {
        for entry in &pack.entries {
            if entry.date == date {
                matched.push(entry.clone());
            }
        }
    }
    Ok(matched)
}

/// 展开事件在 `[range_start_ms, range_end_ms]` 内有交集的所有实例。
/// 跨日事件只产生一个带原 `occurrence_start_ms` 的实例，不会在跨越的每一天重复生成提醒键。
pub fn expand_occurrences(
    event: &CalendarEvent,
    range_start_ms: u64,
    range_end_ms: u64,
) -> Vec<EventOccurrence> {
    if range_end_ms < range_start_ms || event.end_ms < event.start_ms {
        return Vec::new();
    }
    let duration = event.end_ms - event.start_ms;
    let mut results = Vec::new();

    match &event.recurrence {
        RecurrenceRule::None => {
            if event.end_ms >= range_start_ms && event.start_ms <= range_end_ms {
                results.push(make_occurrence(event, event.start_ms, event.end_ms));
            }
        }
        RecurrenceRule::Daily {
            interval,
            count,
            until_date,
        } => {
            let step_days = u64::from((*interval).max(1));
            let until_ms = until_date_end_ms(until_date.as_deref());
            let limit = count
                .unwrap_or(MAX_EXPANSION_ITERATIONS)
                .min(MAX_EXPANSION_ITERATIONS);
            for i in 0..limit {
                let occ_start = event
                    .start_ms
                    .saturating_add(u64::from(i) * step_days * MS_PER_DAY);
                if occ_start > range_end_ms || until_ms.is_some_and(|u| occ_start > u) {
                    break;
                }
                let occ_end = occ_start.saturating_add(duration);
                if occ_end >= range_start_ms {
                    results.push(make_occurrence(event, occ_start, occ_end));
                }
            }
        }
        RecurrenceRule::Weekly {
            interval,
            count,
            until_date,
        } => {
            let step_days = u64::from((*interval).max(1)) * 7;
            let until_ms = until_date_end_ms(until_date.as_deref());
            let limit = count
                .unwrap_or(MAX_EXPANSION_ITERATIONS)
                .min(MAX_EXPANSION_ITERATIONS);
            for i in 0..limit {
                let occ_start = event
                    .start_ms
                    .saturating_add(u64::from(i) * step_days * MS_PER_DAY);
                if occ_start > range_end_ms || until_ms.is_some_and(|u| occ_start > u) {
                    break;
                }
                let occ_end = occ_start.saturating_add(duration);
                if occ_end >= range_start_ms {
                    results.push(make_occurrence(event, occ_start, occ_end));
                }
            }
        }
        RecurrenceRule::Monthly {
            interval,
            count,
            until_date,
        } => {
            let step_months = (*interval).max(1);
            let until_ms = until_date_end_ms(until_date.as_deref());
            let limit = count
                .unwrap_or(MAX_EXPANSION_ITERATIONS)
                .min(MAX_EXPANSION_ITERATIONS);
            for i in 0..limit {
                let occ_start = add_months_utc(event.start_ms, i.saturating_mul(step_months));
                if occ_start > range_end_ms || until_ms.is_some_and(|u| occ_start > u) {
                    break;
                }
                let occ_end = occ_start.saturating_add(duration);
                if occ_end >= range_start_ms {
                    results.push(make_occurrence(event, occ_start, occ_end));
                }
            }
        }
    }

    results
}

fn make_occurrence(event: &CalendarEvent, occ_start: u64, occ_end: u64) -> EventOccurrence {
    EventOccurrence {
        event_id: event.id.clone(),
        title: event.title.clone(),
        occurrence_start_ms: occ_start,
        occurrence_end_ms: occ_end,
        occurrence_key: format!("{}@{}", event.id, occ_start),
    }
}

fn until_date_end_ms(until_date: Option<&str>) -> Option<u64> {
    let raw = until_date?;
    let (y, m, d) = parse_ymd(raw).ok()?;
    let day_start = ymd_to_epoch_ms(y, m, d).ok()?;
    Some(day_start + MS_PER_DAY - 1)
}

/// 收集窗口 `[window_start_ms, window_end_ms]` 内应触发且尚未送达的提醒，
/// 并写入 `delivered_keys` 确保跨日与重复事件绝不重报。
pub fn collect_due_reminders(
    events: &[CalendarEvent],
    window_start_ms: u64,
    window_end_ms: u64,
    delivered_keys: &mut HashSet<String>,
) -> Vec<ReminderItem> {
    if window_end_ms < window_start_ms {
        return Vec::new();
    }
    let mut due = Vec::new();

    for event in events {
        if event.completed || event.remind_before_minutes.is_empty() {
            continue;
        }
        let max_lead_ms = event
            .remind_before_minutes
            .iter()
            .copied()
            .max()
            .unwrap_or(0) as u64
            * MS_PER_MINUTE;
        let search_end = window_end_ms.saturating_add(max_lead_ms);
        let occurrences = expand_occurrences(event, window_start_ms, search_end);

        for occ in occurrences {
            for &before_min in &event.remind_before_minutes {
                let fire_at_ms = occ
                    .occurrence_start_ms
                    .saturating_sub(u64::from(before_min) * MS_PER_MINUTE);
                if fire_at_ms >= window_start_ms && fire_at_ms <= window_end_ms {
                    let delivery_key = format!("{}#-{}m", occ.occurrence_key, before_min);
                    if delivered_keys.insert(delivery_key.clone()) {
                        due.push(ReminderItem {
                            delivery_key,
                            event_id: event.id.clone(),
                            title: event.title.clone(),
                            occurrence_start_ms: occ.occurrence_start_ms,
                            fire_at_ms,
                            remind_before_minutes: before_min,
                        });
                    }
                }
            }
        }
    }

    due.sort_by(|a, b| {
        a.fire_at_ms
            .cmp(&b.fire_at_ms)
            .then_with(|| a.delivery_key.cmp(&b.delivery_key))
    });
    due
}

/// 启动时汇总离线期间错过的提醒（`last_closed_ms` 至 `now_ms`），并与已送达记录去重。
pub fn collect_missed_reminders(
    events: &[CalendarEvent],
    last_closed_ms: u64,
    now_ms: u64,
    delivered_keys: &mut HashSet<String>,
) -> MissedReminderSummary {
    let items = if now_ms >= last_closed_ms {
        collect_due_reminders(events, last_closed_ms, now_ms, delivered_keys)
    } else {
        Vec::new()
    };
    MissedReminderSummary {
        last_closed_ms,
        launched_at_ms: now_ms,
        items,
    }
}

/// 按全部 / 今天 / 七日 / 逾期 / 已完成筛选本地日历事件（Q89 / F03）。
pub fn filter_events(
    events: &[CalendarEvent],
    filter: CalendarFilter,
    now_ms: u64,
) -> Vec<&CalendarEvent> {
    let day_start = (now_ms / MS_PER_DAY) * MS_PER_DAY;
    let day_end = day_start + MS_PER_DAY - 1;
    let seven_days_end = day_start + 7 * MS_PER_DAY - 1;

    events
        .iter()
        .filter(|e| match filter {
            CalendarFilter::All => true,
            CalendarFilter::Today => !expand_occurrences(e, day_start, day_end).is_empty(),
            CalendarFilter::NextSevenDays => {
                !expand_occurrences(e, day_start, seven_days_end).is_empty()
            }
            CalendarFilter::Overdue => !e.completed && e.end_ms < now_ms,
            CalendarFilter::Completed => e.completed,
        })
        .collect()
}

/// 标准 RFC 5545 ICS 导出（纯离线生成，CRLF 换行）。
pub fn export_ics(events: &[CalendarEvent], calendar_name: &str) -> String {
    let mut lines = vec![
        "BEGIN:VCALENDAR".to_owned(),
        "VERSION:2.0".to_owned(),
        "PRODID:-//FolderWeave//LocalCalendar//ZH".to_owned(),
        "CALSCALE:GREGORIAN".to_owned(),
        format!("X-WR-CALNAME:{}", escape_ics_text(calendar_name)),
    ];

    for event in events {
        lines.push("BEGIN:VEVENT".to_owned());
        lines.push(format!("UID:{}", escape_ics_text(&event.id)));
        lines.push(format!("SUMMARY:{}", escape_ics_text(&event.title)));
        if let Some(desc) = &event.description {
            lines.push(format!("DESCRIPTION:{}", escape_ics_text(desc)));
        }
        if event.all_day {
            lines.push(format!(
                "DTSTART;VALUE=DATE:{}",
                format_ics_date(event.start_ms)
            ));
            // RFC 5545 全天事件 DTEND 为排他结束日期
            let end_exclusive = if event.end_ms <= event.start_ms {
                event.start_ms.saturating_add(MS_PER_DAY)
            } else {
                event.end_ms
            };
            lines.push(format!(
                "DTEND;VALUE=DATE:{}",
                format_ics_date(end_exclusive)
            ));
        } else {
            lines.push(format!(
                "DTSTART:{}",
                format_ics_datetime_utc(event.start_ms)
            ));
            lines.push(format!("DTEND:{}", format_ics_datetime_utc(event.end_ms)));
        }
        if let Some(rrule) = format_rrule(&event.recurrence) {
            lines.push(format!("RRULE:{rrule}"));
        }
        if event.completed {
            lines.push("STATUS:COMPLETED".to_owned());
        } else {
            lines.push("STATUS:CONFIRMED".to_owned());
        }
        for &minutes in &event.remind_before_minutes {
            lines.push("BEGIN:VALARM".to_owned());
            lines.push("ACTION:DISPLAY".to_owned());
            lines.push(format!("DESCRIPTION:{}", escape_ics_text(&event.title)));
            lines.push(format!("TRIGGER:-PT{minutes}M"));
            lines.push("END:VALARM".to_owned());
        }
        lines.push("END:VEVENT".to_owned());
    }

    lines.push("END:VCALENDAR".to_owned());
    let mut out = lines.join("\r\n");
    out.push_str("\r\n");
    out
}

/// 标准 RFC 5545 ICS 离线解析导入（支持折行展开、全天/UTC 时间、RRULE、VALARM、转义字符）。
pub fn import_ics(ics_text: &str) -> Result<Vec<CalendarEvent>, ProjectError> {
    parse_events(ics_text, false)
}

/// 持久化导入需要稳定的事件 UID，提醒组件的 UID 不参与事件去重。
pub fn import_ics_with_uid(ics_text: &str) -> Result<Vec<CalendarEvent>, ProjectError> {
    parse_events(ics_text, true)
}

fn parse_events(ics_text: &str, require_uid: bool) -> Result<Vec<CalendarEvent>, ProjectError> {
    let lines = unfold_ics_lines(ics_text);
    let mut in_calendar = false;
    let mut saw_calendar = false;
    let mut in_event = false;
    let mut in_alarm = false;

    let mut events = Vec::new();
    let mut uid: Option<String> = None;
    let mut summary: Option<String> = None;
    let mut description: Option<String> = None;
    let mut all_day = false;
    let mut start_ms: Option<u64> = None;
    let mut end_ms: Option<u64> = None;
    let mut recurrence = RecurrenceRule::None;
    let mut completed = false;
    let mut reminders: Vec<u32> = Vec::new();

    for line in lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let upper = trimmed.to_ascii_uppercase();
        if upper == "BEGIN:VCALENDAR" {
            in_calendar = true;
            saw_calendar = true;
            continue;
        }
        if upper == "END:VCALENDAR" {
            in_calendar = false;
            continue;
        }
        if !in_calendar {
            continue;
        }
        if upper == "BEGIN:VEVENT" {
            in_event = true;
            in_alarm = false;
            uid = None;
            summary = None;
            description = None;
            all_day = false;
            start_ms = None;
            end_ms = None;
            recurrence = RecurrenceRule::None;
            completed = false;
            reminders.clear();
            continue;
        }
        if upper == "END:VEVENT" {
            if !in_event {
                return Err(ProjectError::InvalidMetadata);
            }
            let ev_start = start_ms.ok_or(ProjectError::InvalidMetadata)?;
            let ev_end = end_ms.unwrap_or_else(|| {
                if all_day {
                    ev_start.saturating_add(MS_PER_DAY)
                } else {
                    ev_start
                }
            });
            if ev_end < ev_start {
                return Err(ProjectError::InvalidMetadata);
            }
            let title = summary
                .take()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .ok_or(ProjectError::InvalidMetadata)?;
            events.push(CalendarEvent {
                id: match uid.take() {
                    Some(id) => id,
                    None if !require_uid => Uuid::new_v4().to_string(),
                    None => return Err(ProjectError::InvalidMetadata),
                },
                title,
                description: description.take(),
                all_day,
                start_ms: ev_start,
                end_ms: ev_end,
                recurrence: std::mem::take(&mut recurrence),
                remind_before_minutes: std::mem::take(&mut reminders),
                completed,
                source: CalendarEventSource::Manual,
                linked_id: None,
            });
            in_event = false;
            in_alarm = false;
            continue;
        }
        if !in_event {
            continue;
        }
        if upper == "BEGIN:VALARM" {
            in_alarm = true;
            continue;
        }
        if upper == "END:VALARM" {
            in_alarm = false;
            continue;
        }

        let Some((raw_key, raw_value)) = trimmed.split_once(':') else {
            continue;
        };
        let mut key_parts = raw_key.split(';');
        let prop_name = key_parts
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_uppercase();
        let params: Vec<String> = key_parts.map(|p| p.trim().to_ascii_uppercase()).collect();

        if in_alarm {
            if prop_name == "TRIGGER" {
                if let Some(mins) = parse_ics_trigger_minutes(raw_value.trim()) {
                    if !reminders.contains(&mins) {
                        reminders.push(mins);
                    }
                }
            }
            continue;
        }

        match prop_name.as_str() {
            "UID" => {
                if require_uid && (uid.is_some() || raw_value.trim().is_empty()) {
                    return Err(ProjectError::InvalidMetadata);
                }
                uid = Some(unescape_ics_text(raw_value));
            }
            "SUMMARY" => summary = Some(unescape_ics_text(raw_value)),
            "DESCRIPTION" => description = Some(unescape_ics_text(raw_value)),
            "DTSTART" => {
                let (ms, is_date) = parse_ics_datetime(&params, raw_value.trim())?;
                start_ms = Some(ms);
                all_day = is_date;
            }
            "DTEND" => {
                let (ms, _) = parse_ics_datetime(&params, raw_value.trim())?;
                end_ms = Some(ms);
            }
            "RRULE" => {
                recurrence = parse_rrule(raw_value.trim())?;
            }
            "STATUS" => {
                completed = raw_value.trim().eq_ignore_ascii_case("COMPLETED");
            }
            _ => {}
        }
    }

    if !saw_calendar || in_calendar || in_event {
        return Err(ProjectError::InvalidMetadata);
    }
    Ok(events)
}

fn unfold_ics_lines(input: &str) -> Vec<String> {
    let normalized = input.replace("\r\n", "\n");
    let mut out: Vec<String> = Vec::new();
    for raw_line in normalized.split('\n') {
        if (raw_line.starts_with(' ') || raw_line.starts_with('\t')) && !out.is_empty() {
            if let Some(last) = out.last_mut() {
                last.push_str(&raw_line[1..]);
            }
        } else {
            out.push(raw_line.to_owned());
        }
    }
    out
}

fn escape_ics_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            _ => out.push(ch),
        }
    }
    out
}

fn unescape_ics_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') | Some('N') => out.push('\n'),
                Some(',') => out.push(','),
                Some(';') => out.push(';'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn parse_ics_datetime(params: &[String], value: &str) -> Result<(u64, bool), ProjectError> {
    let is_date_param = params.iter().any(|p| p == "VALUE=DATE");
    if is_date_param || (value.len() == 8 && value.bytes().all(|b| b.is_ascii_digit())) {
        let (y, m, d) = parse_ymd_compact(value)?;
        return Ok((ymd_to_epoch_ms(y, m, d)?, true));
    }

    let cleaned = value.strip_suffix('Z').unwrap_or(value);
    if cleaned.len() != 15 || cleaned.as_bytes()[8] != b'T' {
        return Err(ProjectError::InvalidMetadata);
    }
    let (y, m, d) = parse_ymd_compact(&cleaned[0..8])?;
    let time_part = &cleaned[9..15];
    if !time_part.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ProjectError::InvalidMetadata);
    }
    let hour: u32 = time_part[0..2]
        .parse()
        .map_err(|_| ProjectError::InvalidMetadata)?;
    let minute: u32 = time_part[2..4]
        .parse()
        .map_err(|_| ProjectError::InvalidMetadata)?;
    let second: u32 = time_part[4..6]
        .parse()
        .map_err(|_| ProjectError::InvalidMetadata)?;
    Ok((ymd_hms_to_epoch_ms(y, m, d, hour, minute, second)?, false))
}

fn format_rrule(rule: &RecurrenceRule) -> Option<String> {
    let (freq, interval, count, until) = match rule {
        RecurrenceRule::None => return None,
        RecurrenceRule::Daily {
            interval,
            count,
            until_date,
        } => ("DAILY", *interval, *count, until_date.as_deref()),
        RecurrenceRule::Weekly {
            interval,
            count,
            until_date,
        } => ("WEEKLY", *interval, *count, until_date.as_deref()),
        RecurrenceRule::Monthly {
            interval,
            count,
            until_date,
        } => ("MONTHLY", *interval, *count, until_date.as_deref()),
    };
    let mut parts = vec![format!("FREQ={freq}")];
    if interval > 1 {
        parts.push(format!("INTERVAL={interval}"));
    }
    if let Some(c) = count {
        parts.push(format!("COUNT={c}"));
    }
    if let Some(u) = until {
        if let Ok((y, m, d)) = parse_ymd(u) {
            parts.push(format!("UNTIL={y:04}{m:02}{d:02}T235959Z"));
        }
    }
    Some(parts.join(";"))
}

fn parse_rrule(raw: &str) -> Result<RecurrenceRule, ProjectError> {
    let mut freq: Option<String> = None;
    let mut interval: u32 = 1;
    let mut count: Option<u32> = None;
    let mut until_date: Option<String> = None;

    for pair in raw.split(';') {
        let Some((k, v)) = pair.split_once('=') else {
            continue;
        };
        match k.trim().to_ascii_uppercase().as_str() {
            "FREQ" => freq = Some(v.trim().to_ascii_uppercase()),
            "INTERVAL" => {
                interval = v
                    .trim()
                    .parse::<u32>()
                    .map_err(|_| ProjectError::InvalidMetadata)?
                    .max(1);
            }
            "COUNT" => {
                count = Some(
                    v.trim()
                        .parse::<u32>()
                        .map_err(|_| ProjectError::InvalidMetadata)?,
                );
            }
            "UNTIL" => {
                let (ms, _) = parse_ics_datetime(&[], v.trim())?;
                let (y, m, d, _, _, _) = epoch_ms_to_ymd_hms(ms);
                until_date = Some(format_ymd(y, m, d));
            }
            _ => {}
        }
    }

    match freq.as_deref() {
        Some("DAILY") => Ok(RecurrenceRule::Daily {
            interval,
            count,
            until_date,
        }),
        Some("WEEKLY") => Ok(RecurrenceRule::Weekly {
            interval,
            count,
            until_date,
        }),
        Some("MONTHLY") => Ok(RecurrenceRule::Monthly {
            interval,
            count,
            until_date,
        }),
        _ => Err(ProjectError::InvalidMetadata),
    }
}

fn parse_ics_trigger_minutes(raw: &str) -> Option<u32> {
    let s = raw.trim().to_ascii_uppercase();
    let rest = s.strip_prefix("-P")?;
    if let Some(time_part) = rest.strip_prefix('T') {
        if let Some(mins) = time_part.strip_suffix('M') {
            return mins.parse::<u32>().ok();
        }
        if let Some(hours) = time_part.strip_suffix('H') {
            return hours.parse::<u32>().ok().map(|h| h.saturating_mul(60));
        }
        if let Some(secs) = time_part.strip_suffix('S') {
            return secs.parse::<u32>().ok().map(|sec| sec / 60);
        }
    }
    if let Some(days) = rest.strip_suffix('D') {
        return days.parse::<u32>().ok().map(|d| d.saturating_mul(1440));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(y: i32, m: u32, d: u32, h: u32, min: u32) -> u64 {
        ymd_hms_to_epoch_ms(y, m, d, h, min, 0).unwrap()
    }

    #[test]
    fn default_calendar_settings_disable_background_and_enable_missed_summary() {
        let settings = CalendarSettings::default();
        assert!(!settings.background_enabled);
        assert!(!settings.tray_resident);
        assert!(!settings.auto_start);
        assert!(settings.missed_summary_on_launch);
        assert!(!settings.background_watcher);
        assert!(!settings.scheduled_tasks);
        assert!(!settings.background_reminders);
        assert_eq!(
            settings.on_window_close(),
            WindowCloseAction::QuitApplication
        );
    }

    #[test]
    fn f04_close_window_vs_full_quit_leaves_no_residual_tasks() {
        let settings = CalendarSettings {
            background_enabled: true,
            tray_resident: true,
            background_watcher: true,
            scheduled_tasks: true,
            background_reminders: true,
            ..Default::default()
        };

        let mut rt = BackgroundRuntime::default();
        rt.apply_settings(&settings);
        assert!(rt.has_active_tasks());

        // 关窗仅隐藏到托盘，后台按配置保持
        assert_eq!(
            rt.handle_window_close(&settings),
            WindowCloseAction::HideToTray
        );
        assert!(rt.in_tray);
        assert!(rt.watcher_running);

        // 完全退出后零残留任务
        rt.full_quit();
        assert!(!rt.has_active_tasks());
        assert!(!rt.in_tray);
        assert!(!rt.watcher_running);
        assert!(!rt.scheduler_running);
        assert!(!rt.reminder_worker_running);
    }

    #[test]
    fn cross_day_and_recurring_reminders_never_double_fire() {
        // 跨 3 天事件：2026-07-01 09:00 ~ 2026-07-03 18:00，提前 15 分钟提醒
        let cross_day = CalendarEvent {
            id: "ev-cross".to_owned(),
            title: "现场踏勘".to_owned(),
            description: None,
            all_day: false,
            start_ms: ms(2026, 7, 1, 9, 0),
            end_ms: ms(2026, 7, 3, 18, 0),
            recurrence: RecurrenceRule::None,
            remind_before_minutes: vec![15],
            completed: false,
            source: CalendarEventSource::Manual,
            linked_id: None,
        };
        // 每日重复事件：连续 3 天 10:00，提前 10 分钟提醒
        let daily = CalendarEvent {
            id: "ev-daily".to_owned(),
            title: "站会同步".to_owned(),
            description: None,
            all_day: false,
            start_ms: ms(2026, 7, 1, 10, 0),
            end_ms: ms(2026, 7, 1, 10, 30),
            recurrence: RecurrenceRule::Daily {
                interval: 1,
                count: Some(3),
                until_date: None,
            },
            remind_before_minutes: vec![10],
            completed: false,
            source: CalendarEventSource::WorkItem,
            linked_id: Some("w-1".to_owned()),
        };

        let events = vec![cross_day, daily];
        let mut delivered = HashSet::new();

        // Day 1 扫描：跨日事件触发 1 次 + 每日重复第 1 次
        let d1 = collect_due_reminders(
            &events,
            ms(2026, 7, 1, 0, 0),
            ms(2026, 7, 1, 23, 59),
            &mut delivered,
        );
        assert_eq!(d1.len(), 2);

        // 重叠窗口再次扫描：已送达键严格去重，返回 0
        let d1_repeat = collect_due_reminders(
            &events,
            ms(2026, 7, 1, 0, 0),
            ms(2026, 7, 1, 23, 59),
            &mut delivered,
        );
        assert!(d1_repeat.is_empty());

        // Day 2 扫描：跨日事件不再重报，仅每日重复第 2 次触发
        let d2 = collect_due_reminders(
            &events,
            ms(2026, 7, 2, 0, 0),
            ms(2026, 7, 2, 23, 59),
            &mut delivered,
        );
        assert_eq!(d2.len(), 1);
        assert_eq!(d2[0].event_id, "ev-daily");
    }

    #[test]
    fn missed_reminders_on_launch_and_filters_work() {
        let e1 = CalendarEvent {
            id: "e-overdue".to_owned(),
            title: "施工图截止".to_owned(),
            description: None,
            all_day: false,
            start_ms: ms(2026, 8, 10, 14, 0),
            end_ms: ms(2026, 8, 10, 15, 0),
            recurrence: RecurrenceRule::None,
            remind_before_minutes: vec![30],
            completed: false,
            source: CalendarEventSource::ProjectDeadline,
            linked_id: None,
        };
        let e2 = CalendarEvent {
            id: "e-done".to_owned(),
            title: "已完成归档".to_owned(),
            description: None,
            all_day: false,
            start_ms: ms(2026, 8, 10, 16, 0),
            end_ms: ms(2026, 8, 10, 17, 0),
            recurrence: RecurrenceRule::None,
            remind_before_minutes: vec![30],
            completed: true,
            source: CalendarEventSource::Manual,
            linked_id: None,
        };
        let events = vec![e1, e2];
        let mut delivered = HashSet::new();

        // 离线窗口覆盖 13:00 ~ 18:00：仅未完成的 e-overdue 被汇总
        let missed = collect_missed_reminders(
            &events,
            ms(2026, 8, 10, 13, 0),
            ms(2026, 8, 10, 18, 0),
            &mut delivered,
        );
        assert_eq!(missed.items.len(), 1);
        assert_eq!(missed.items[0].event_id, "e-overdue");

        let overdue = filter_events(&events, CalendarFilter::Overdue, ms(2026, 8, 10, 18, 0));
        assert_eq!(overdue.len(), 1);
        assert_eq!(overdue[0].id, "e-overdue");

        let done = filter_events(&events, CalendarFilter::Completed, ms(2026, 8, 10, 18, 0));
        assert_eq!(done.len(), 1);
        assert_eq!(done[0].id, "e-done");
    }

    #[test]
    fn holiday_pack_overlay_and_ics_roundtrip_work_offline() {
        let pack = HolidayPack {
            id: "cn-2026".to_owned(),
            name: "2026 本地节假日与调休包".to_owned(),
            year: 2026,
            entries: vec![
                HolidayEntry {
                    date: "2026-10-01".to_owned(),
                    name: "国庆节".to_owned(),
                    kind: HolidayKind::PublicHoliday,
                },
                HolidayEntry {
                    date: "2026-10-10".to_owned(),
                    name: "国庆调休上班".to_owned(),
                    kind: HolidayKind::AdjustedWorkday,
                },
            ],
        };
        let hits = overlay_holidays("2026-10-10", &[pack]).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].kind, HolidayKind::AdjustedWorkday);

        let original = vec![
            CalendarEvent {
                id: "ics-1".to_owned(),
                title: "结构审图, 第一轮; 复核".to_owned(),
                description: Some("第一行\n第二行\\说明".to_owned()),
                all_day: false,
                start_ms: ms(2026, 9, 15, 9, 30),
                end_ms: ms(2026, 9, 15, 11, 0),
                recurrence: RecurrenceRule::Weekly {
                    interval: 2,
                    count: Some(4),
                    until_date: None,
                },
                remind_before_minutes: vec![15, 60],
                completed: false,
                source: CalendarEventSource::Manual,
                linked_id: None,
            },
            CalendarEvent {
                id: "ics-allday".to_owned(),
                title: "全天节点交付".to_owned(),
                description: None,
                all_day: true,
                start_ms: ymd_to_epoch_ms(2026, 12, 31).unwrap(),
                end_ms: ymd_to_epoch_ms(2027, 1, 1).unwrap(),
                recurrence: RecurrenceRule::None,
                remind_before_minutes: vec![],
                completed: true,
                source: CalendarEventSource::Manual,
                linked_id: None,
            },
        ];

        let ics = export_ics(&original, "织档项目日历");
        assert!(ics.contains("BEGIN:VCALENDAR"));
        assert!(ics.contains("RRULE:FREQ=WEEKLY;INTERVAL=2;COUNT=4"));
        assert!(ics.contains("TRIGGER:-PT15M"));

        let parsed = import_ics(&ics).unwrap();
        assert_eq!(parsed, original);

        // 非法文本导入报错
        assert_eq!(
            import_ics("NOT A CALENDAR"),
            Err(ProjectError::InvalidMetadata)
        );
    }

    #[test]
    fn monthly_recurrence_clamps_month_end_without_drifting() {
        let monthly = CalendarEvent {
            id: "ev-monthly".to_owned(),
            title: "月末例会".to_owned(),
            description: None,
            all_day: true,
            start_ms: ymd_to_epoch_ms(2026, 1, 31).unwrap(),
            end_ms: ymd_to_epoch_ms(2026, 2, 1).unwrap(),
            recurrence: RecurrenceRule::Monthly {
                interval: 1,
                count: Some(3),
                until_date: None,
            },
            remind_before_minutes: vec![60],
            completed: false,
            source: CalendarEventSource::Manual,
            linked_id: None,
        };
        let occs = expand_occurrences(
            &monthly,
            ymd_to_epoch_ms(2026, 1, 1).unwrap(),
            ymd_to_epoch_ms(2026, 4, 1).unwrap(),
        );
        assert_eq!(occs.len(), 3);
        assert_eq!(
            occs[0].occurrence_start_ms,
            ymd_to_epoch_ms(2026, 1, 31).unwrap()
        );
        assert_eq!(
            occs[1].occurrence_start_ms,
            ymd_to_epoch_ms(2026, 2, 28).unwrap()
        );
        assert_eq!(
            occs[2].occurrence_start_ms,
            ymd_to_epoch_ms(2026, 3, 31).unwrap()
        );
    }
}
