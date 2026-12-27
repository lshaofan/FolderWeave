use super::*;
use std::collections::{BTreeMap, HashSet};
use weave_app::work::calendar::{
    collect_due_reminders, expand_occurrences, export_ics, import_ics_with_uid as import_ics,
    overlay_holidays, CalendarEvent, CalendarEventSource, EventOccurrence, HolidayEntry,
    HolidayPack, RecurrenceRule, ReminderItem,
};

const DAY: u64 = 86_400_000;
const MAX_TIME: u64 = 253_402_300_799_999;
const MAX_EVENTS: usize = 1000;
const MAX_ICS_BYTES: usize = 2 * 1024 * 1024;

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Store {
    revision: u64,
    events: Vec<CalendarEvent>,
    last_checked: Option<u64>,
    delivered: BTreeMap<String, u64>,
    #[serde(default)]
    holiday_packs: Vec<HolidayPack>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Query {
    space_id: String,
    range_start_ms: u64,
    range_end_ms: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    space_id: String,
    revision: u64,
    entries: Vec<Entry>,
    reviews: Vec<Review>,
    holidays: Vec<HolidayEntry>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    event: CalendarEvent,
    occurrences: Vec<EventOccurrence>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Review {
    id: String,
    project_id: String,
    title: String,
    scheduled_at_ms: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Scope {
    space_id: String,
    revision: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreview {
    revision: u64,
    events: Vec<CalendarEvent>,
    duplicates: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedFile {
    file_name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reminders {
    missed: bool,
    items: Vec<ReminderItem>,
}

fn fail(code: &'static str) -> Error {
    Error::Query { code }
}

fn read(path: &Path) -> Result<Store> {
    match fs::read(path) {
        Ok(bytes) => {
            serde_json::from_slice(&bytes).map_err(|_| WorkspaceError::StorageError.into())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Store::default()),
        Err(_) => Err(WorkspaceError::StorageError.into()),
    }
}

fn check_scope(active: &str, requested: &str) -> Result<()> {
    if active == requested {
        Ok(())
    } else {
        Err(fail("STALE_SESSION"))
    }
}

fn check_revision(store: &Store, revision: u64) -> Result<()> {
    if store.revision == revision {
        Ok(())
    } else {
        Err(fail("STALE_CALENDAR"))
    }
}

fn valid_event(event: &CalendarEvent) -> bool {
    let rule_ok = match &event.recurrence {
        RecurrenceRule::None => true,
        RecurrenceRule::Daily {
            interval,
            count,
            until_date,
        }
        | RecurrenceRule::Weekly {
            interval,
            count,
            until_date,
        }
        | RecurrenceRule::Monthly {
            interval,
            count,
            until_date,
        } => {
            let until_ok = until_date
                .as_deref()
                .is_none_or(|date| overlay_holidays(date, &[]).is_ok());
            (1..=365).contains(interval)
                && count.is_none_or(|n| (1..=4096).contains(&n))
                && (count.is_none() || until_date.is_none())
                && until_ok
                && !expand_occurrences(event, event.start_ms, event.start_ms).is_empty()
        }
    };
    event.source == CalendarEventSource::Manual
        && event.linked_id.is_none()
        && !event.id.trim().is_empty()
        && event.id.len() <= 250
        && !event.id.chars().any(char::is_control)
        && !event.title.trim().is_empty()
        && event.title.len() <= 800
        && !event.title.chars().any(char::is_control)
        && event
            .description
            .as_ref()
            .is_none_or(|value| value.len() <= 4096 && !value.contains('\0'))
        && event.start_ms < event.end_ms
        && event.end_ms <= MAX_TIME
        && (!event.all_day
            || (event.start_ms.is_multiple_of(DAY) && event.end_ms.is_multiple_of(DAY)))
        && event.remind_before_minutes.len() <= 8
        && event
            .remind_before_minutes
            .iter()
            .all(|lead| *lead <= 7 * 1440)
        && rule_ok
}

fn save(path: &Path, store: &mut Store) -> Result<u64> {
    if !store
        .events
        .iter()
        .any(|e| !e.completed && !e.remind_before_minutes.is_empty())
    {
        store.last_checked = None;
    } else if store.last_checked.is_none() {
        store.last_checked = Some(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|_| WorkspaceError::StorageError)?
                .as_millis() as u64,
        );
    }
    store.revision = store
        .revision
        .checked_add(1)
        .ok_or(WorkspaceError::StorageError)?;
    workbench_hub::atomic_write_json(path, store)?;
    Ok(store.revision)
}

fn parse_import(text: &str, store: &Store) -> Result<ImportPreview> {
    if text.len() > MAX_ICS_BYTES {
        return Err(fail("INVALID_ICS"));
    }
    // 引擎仅展开 UTC、全天及基本重复规则。拒绝会被误解为 UTC 的浮动时间和不支持的变体。
    let mut lines: Vec<String> = Vec::new();
    for line in text.lines() {
        if line.starts_with([' ', '\t']) {
            if let Some(previous) = lines.last_mut() {
                previous.push_str(&line[1..]);
            }
        } else {
            lines.push(line.to_owned());
        }
    }

    for line in &lines {
        let Some((head, value)) = line.split_once(':') else {
            continue;
        };
        let name = head
            .split(';')
            .next()
            .unwrap_or_default()
            .to_ascii_uppercase();
        match name.as_str() {
            "CLASS" if !value.trim().eq_ignore_ascii_case("PUBLIC") => {
                return Err(fail("UNSUPPORTED_ICS"))
            }
            _ => {}
        }
        let unsupported = match name.as_str() {
            "DTSTART" | "DTEND" => {
                !value.is_ascii()
                    || (value.len() != 8 && !value.ends_with('Z'))
                    || head.to_ascii_uppercase().contains("TZID=")
            }
            "RRULE" => value.split(';').any(|part| {
                part.split_once('=').is_none_or(|(key, value)| {
                    match key.to_ascii_uppercase().as_str() {
                        "UNTIL" => {
                            !value.is_ascii() || (value.len() != 8 && !value.ends_with("T235959Z"))
                        }
                        "INTERVAL" => value.parse::<u32>().ok().is_none_or(|n| n == 0),
                        "FREQ" | "COUNT" => false,
                        _ => true,
                    }
                })
            }),
            "EXDATE" | "RDATE" | "RECURRENCE-ID" | "DURATION" => true,
            _ => false,
        };
        if unsupported {
            return Err(fail("UNSUPPORTED_ICS"));
        }
    }
    let imported = import_ics(text).map_err(|_| fail("INVALID_ICS"))?;
    if imported.is_empty()
        || imported.len() > MAX_EVENTS
        || imported.iter().any(|event| !valid_event(event))
    {
        return Err(fail("INVALID_ICS"));
    }
    let mut present: HashSet<&str> = store.events.iter().map(|event| event.id.as_str()).collect();
    let mut duplicates = 0;
    let mut events = Vec::new();
    for event in &imported {
        if present.insert(&event.id) {
            events.push(event.clone());
        } else {
            duplicates += 1;
        }
    }
    if store.events.len() + events.len() > MAX_EVENTS {
        return Err(fail("CALENDAR_LIMIT"));
    }
    Ok(ImportPreview {
        revision: store.revision,
        events,
        duplicates,
    })
}

impl Desktop {
    fn calendar_path(&self, space: &str) -> PathBuf {
        self.root
            .join("suite-state")
            .join(format!("{space}-calendar.json"))
    }

    pub fn work_calendar_read(&self, session: &str, query: Query) -> Result<View> {
        let mut scope = self.active(session)?;
        let active = scope.store()?.current()?.active_id;
        check_scope(&active, &query.space_id)?;
        let space = sanitize_space_id(&active);
        if query.range_end_ms > MAX_TIME
            || query.range_end_ms < query.range_start_ms
            || query.range_end_ms - query.range_start_ms > 45 * DAY
        {
            return Err(fail("INVALID_INPUT"));
        }
        let store = read(&self.calendar_path(&space))?;
        let state = read_work_suite_state(&self.work_suite_state_path(&space))?;
        let reviews = state
            .review_sessions
            .into_iter()
            .filter_map(|review| {
                let scheduled_at_ms = review
                    .scheduled_at_ms
                    .filter(|ms| (query.range_start_ms..=query.range_end_ms).contains(ms))?;
                Some(Review {
                    id: review.id,
                    project_id: review.project_id?,
                    title: review.title,
                    scheduled_at_ms,
                })
            })
            .collect();
        let entries = store
            .events
            .into_iter()
            .filter_map(|event| {
                let occurrences =
                    expand_occurrences(&event, query.range_start_ms, query.range_end_ms);
                (!occurrences.is_empty()).then_some(Entry { event, occurrences })
            })
            .collect();
        let holidays = store
            .holiday_packs
            .into_iter()
            .flat_map(|pack| pack.entries)
            .collect();
        Ok(View {
            space_id: active,
            revision: store.revision,
            entries,
            reviews,
            holidays,
        })
    }

    pub fn work_calendar_save(
        &self,
        session: &str,
        scope: Scope,
        event: CalendarEvent,
    ) -> Result<u64> {
        let (mut lock, space) = self.work_suite_write_scope(session, "")?;
        check_scope(&lock.store()?.current()?.active_id, &scope.space_id)?;
        if !valid_event(&event) {
            return Err(fail("INVALID_INPUT"));
        }
        let path = self.calendar_path(&space);
        let mut store = read(&path)?;
        let index = store.events.iter().position(|old| old.id == event.id);
        if index.is_some_and(|i| store.events[i] == event) {
            return Ok(store.revision);
        }
        check_revision(&store, scope.revision)?;
        if let Some(i) = index {
            store.events[i] = event;
        } else if store.events.len() < MAX_EVENTS {
            store.events.push(event);
        } else {
            return Err(fail("CALENDAR_LIMIT"));
        }
        save(&path, &mut store)
    }

    pub fn work_calendar_import_preview(
        &self,
        session: &str,
        space_id: &str,
        text: &str,
    ) -> Result<ImportPreview> {
        let mut scope = self.active(session)?;
        let active = scope.store()?.current()?.active_id;
        check_scope(&active, space_id)?;
        parse_import(
            text,
            &read(&self.calendar_path(&sanitize_space_id(&active)))?,
        )
    }

    pub fn work_calendar_import_apply(
        &self,
        session: &str,
        scope: Scope,
        text: &str,
    ) -> Result<u64> {
        let (mut lock, space) = self.work_suite_write_scope(session, "")?;
        check_scope(&lock.store()?.current()?.active_id, &scope.space_id)?;
        let path = self.calendar_path(&space);
        let mut store = read(&path)?;
        let preview = parse_import(text, &store)?;
        if preview.events.is_empty() {
            return Ok(store.revision);
        }
        check_revision(&store, scope.revision)?;
        store.events.extend(preview.events);
        save(&path, &mut store)
    }

    pub fn work_calendar_holiday_apply(
        &self,
        session: &str,
        scope: Scope,
        text: &str,
    ) -> Result<u64> {
        let (mut lock, space) = self.work_suite_write_scope(session, "")?;
        check_scope(&lock.store()?.current()?.active_id, &scope.space_id)?;
        if text.len() > 512 * 1024 {
            return Err(fail("INVALID_HOLIDAY_PACK"));
        }
        let pack: HolidayPack =
            serde_json::from_str(text).map_err(|_| fail("INVALID_HOLIDAY_PACK"))?;
        let prefix = format!("{:04}-", pack.year);
        let valid_label = |value: &str| {
            !value.trim().is_empty() && value.len() <= 200 && !value.chars().any(char::is_control)
        };
        let mut dates = HashSet::new();
        if !valid_label(&pack.id)
            || !valid_label(&pack.name)
            || !(1970..=9999).contains(&pack.year)
            || pack.entries.is_empty()
            || pack.entries.len() > 366
            || pack.entries.iter().any(|entry| {
                !dates.insert(entry.date.clone())
                    || !entry.date.starts_with(&prefix)
                    || overlay_holidays(&entry.date, &[]).is_err()
                    || !valid_label(&entry.name)
            })
        {
            return Err(fail("INVALID_HOLIDAY_PACK"));
        }
        let path = self.calendar_path(&space);
        let mut store = read(&path)?;
        let index = store.holiday_packs.iter().position(|old| old.id == pack.id);
        if index.is_some_and(|i| store.holiday_packs[i] == pack) {
            return Ok(store.revision);
        }
        check_revision(&store, scope.revision)?;
        if let Some(i) = index {
            store.holiday_packs[i] = pack;
        } else if store.holiday_packs.len() < 20 {
            store.holiday_packs.push(pack);
        } else {
            return Err(fail("CALENDAR_LIMIT"));
        }
        save(&path, &mut store)
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub fn work_calendar_export_to(
        &self,
        session: &str,
        scope: Scope,
        destination: &Path,
    ) -> Result<SavedFile> {
        let mut lock = self.active(session)?;
        let active = lock.store()?.current()?.active_id;
        check_scope(&active, &scope.space_id)?;
        let store = read(&self.calendar_path(&sanitize_space_id(&active)))?;
        check_revision(&store, scope.revision)?;
        let file_name = destination
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| fail("INVALID_INPUT"))?;

        if !file_name.to_ascii_lowercase().ends_with(".ics") {
            return Err(fail("INVALID_INPUT"));
        }
        let mut events = store.events;
        for event in &mut events {
            event.description = None;
        }
        let content = export_ics(&events, "FolderWeave");
        workbench_hub::reports::publish(
            &self.root,
            destination,
            "ics",
            content.as_bytes(),
            || {
                check_scope(&lock.store()?.current()?.active_id, &scope.space_id)?;
                check_revision(
                    &read(&self.calendar_path(&sanitize_space_id(&active)))?,
                    scope.revision,
                )
            },
        )?;
        Ok(SavedFile {
            file_name: file_name.to_owned(),
        })
    }

    pub fn work_calendar_reminders(
        &self,
        session: &str,
        space_id: &str,
        missed: bool,
    ) -> Result<Reminders> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| WorkspaceError::StorageError)?
            .as_millis() as u64;
        self.calendar_reminders_at(session, space_id, missed, now)
    }

    fn calendar_reminders_at(
        &self,
        session: &str,
        space_id: &str,
        missed: bool,
        now: u64,
    ) -> Result<Reminders> {
        let (mut lock, space) = self.work_suite_write_scope(session, "")?;
        check_scope(&lock.store()?.current()?.active_id, space_id)?;
        let path = self.calendar_path(&space);
        let mut store = read(&path)?;
        if !store
            .events
            .iter()
            .any(|event| !event.completed && !event.remind_before_minutes.is_empty())
        {
            return Ok(Reminders {
                missed,
                items: vec![],
            });
        }
        let settings =
            read_work_suite_state(&self.work_suite_state_path(&space))?.calendar_settings;
        let earliest = now.saturating_sub(30 * DAY);
        store.delivered.retain(|_, tick| *tick >= earliest);
        let mut keys = store.delivered.keys().cloned().collect();
        let items = match store.last_checked {
            Some(last) if (!missed || settings.missed_summary_on_launch) && last <= now => {
                collect_due_reminders(&store.events, last.max(earliest), now, &mut keys)
            }
            _ => vec![],
        };
        for item in &items {
            store
                .delivered
                .insert(item.delivery_key.clone(), item.fire_at_ms);
        }
        store.last_checked = Some(now);
        workbench_hub::atomic_write_json(&path, &store)?;
        Ok(Reminders { missed, items })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:calendar-fixture\r\nSUMMARY:Planning\r\nDTSTART:20280301T163000Z\r\nDTEND:20280301T173000Z\r\nRRULE:FREQ=DAILY;INTERVAL=1;COUNT=3\r\nBEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT15M\r\nEND:VALARM\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    fn guard(active: &str, revision: u64) -> Scope {
        Scope {
            space_id: active.to_owned(),
            revision,
        }
    }

    #[test]
    fn work_calendar_roundtrips_utc_occurrences_and_delivered_reminders() {
        let home = tempfile::tempdir().unwrap();
        let host = Desktop::new(home.path().to_owned());
        let view = host.current().unwrap();
        let s = &view.session;
        let active = &view.active_id;
        let preview = host
            .work_calendar_import_preview(s, active, SAMPLE)
            .unwrap();
        let original = preview.events[0].clone();
        assert_eq!(preview.revision, 0);
        assert_eq!(
            host.work_calendar_import_apply(s, guard(active, 0), SAMPLE)
                .unwrap(),
            1
        );
        assert_eq!(
            host.work_calendar_import_apply(s, guard(active, 0), SAMPLE)
                .unwrap(),
            1
        );
        assert_eq!(
            host.work_calendar_import_preview(s, active, SAMPLE)
                .unwrap()
                .duplicates,
            1
        );

        let readback = host
            .work_calendar_read(
                s,
                Query {
                    space_id: active.clone(),
                    range_start_ms: original.start_ms - DAY,
                    range_end_ms: original.end_ms + DAY * 3,
                },
            )
            .unwrap();
        assert_eq!(readback.entries.len(), 1);
        assert_eq!(readback.entries[0].event, original);
        assert_eq!(
            readback.entries[0].occurrences[2].occurrence_start_ms,
            original.start_ms + 2 * DAY
        );

        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            let output = tempfile::tempdir().unwrap();
            let file = output.path().join("calendar-fixture.ics");
            host.work_calendar_export_to(s, guard(active, 1), &file)
                .unwrap();
            let text = fs::read_to_string(&file).unwrap();
            assert_eq!(import_ics(&text).unwrap(), vec![original.clone()]);
            assert!(host
                .work_calendar_export_to(s, guard(active, 1), &file)
                .is_err());
            assert_eq!(fs::read_to_string(&file).unwrap(), text);
        }

        assert!(host
            .work_calendar_import_preview(
                s,
                active,
                &SAMPLE.replace(
                    "UID:calendar-fixture",
                    "UID:calendar-fixture\r\nCLASS:PRIVATE"
                )
            )
            .is_err());
        assert!(host
            .work_calendar_import_preview(
                s,
                active,
                &SAMPLE.replace(
                    "UID:calendar-fixture",
                    "BEGIN:VALARM\r\nUID:alarm\r\nEND:VALARM"
                )
            )
            .is_err());
        assert!(host
            .work_calendar_import_preview(s, active, &SAMPLE.replace("UID:calendar-fixture", ""))
            .is_err());
        assert!(host
            .work_calendar_import_preview(s, active, &SAMPLE.replace("COUNT=3", "UNTIL=20280228"))
            .is_err());
        // 首次检查无需先轮询；相对固定样件设置保存时刻，不依赖宿主日期。
        let path = host.calendar_path(&sanitize_space_id(active));
        let mut saved = read(&path).unwrap();
        assert!(saved.last_checked.is_some());
        saved.last_checked = Some(original.start_ms - DAY);
        workbench_hub::atomic_write_json(&path, &saved).unwrap();
        let missed = host
            .calendar_reminders_at(s, active, true, original.start_ms)
            .unwrap();
        assert!(missed.missed);
        assert_eq!(missed.items.len(), 1);
        assert!(host
            .calendar_reminders_at(s, active, true, original.start_ms)
            .unwrap()
            .items
            .is_empty());
        let due = host
            .calendar_reminders_at(s, active, false, original.start_ms + DAY)
            .unwrap();
        assert!(!due.missed);
        assert_eq!(due.items.len(), 1);
        assert_ne!(missed.items[0].delivery_key, due.items[0].delivery_key);
    }

    #[test]
    fn work_calendar_rejects_ambiguous_import_and_space_switch_preserves_original_store() {
        let dir = tempfile::tempdir().unwrap();
        let host = Desktop::new(dir.path().to_owned());
        let view = host.current().unwrap();
        let event = import_ics(SAMPLE).unwrap().remove(0);
        assert!(matches!(
            host.work_calendar_save(&view.session, guard("wrong-space", 0), event.clone()),
            Err(Error::Query {
                code: "STALE_SESSION"
            })
        ));
        let zoned = SAMPLE.replace(
            "DTSTART:20280301T163000Z",
            "DTSTART;TZID=Asia/Shanghai:20280301T163000",
        );
        assert!(matches!(
            host.work_calendar_import_preview(&view.session, &view.active_id, &zoned),
            Err(Error::Query {
                code: "UNSUPPORTED_ICS"
            })
        ));
        assert!(!host.calendar_path(&view.active_id).exists());
        assert_eq!(
            host.work_calendar_save(&view.session, guard(&view.active_id, 0), event)
                .unwrap(),
            1
        );
        let read_only = host
            .change(|store| store.set_mode(&view.session, AccessMode::ReadOnly))
            .unwrap();
        assert!(matches!(
            host.work_calendar_import_apply(&read_only.session, guard(&view.active_id, 1), SAMPLE),
            Err(Error::Project(ProjectError::ReadOnly))
        ));
    }

    #[test]
    fn work_calendar_stores_an_offline_holiday_pack() {
        let dir = tempfile::tempdir().unwrap();
        let host = Desktop::new(dir.path().to_owned());
        let view = host.current().unwrap();
        let holidays = r#"{"id":"fixture","name":"2028 fixture","year":2028,"entries":[{"date":"2028-03-01","name":"补班","kind":"adjustedWorkday"}]}"#;
        assert_eq!(
            host.work_calendar_holiday_apply(&view.session, guard(&view.active_id, 0), holidays)
                .unwrap(),
            1
        );
        let result = host
            .work_calendar_read(
                &view.session,
                Query {
                    space_id: view.active_id,
                    range_start_ms: 0,
                    range_end_ms: DAY,
                },
            )
            .unwrap();
        assert_eq!(result.holidays.len(), 1);
        assert_eq!(result.holidays[0].name, "补班");
    }
}
