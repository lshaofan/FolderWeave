//! v0.6 项目工作、排期进度、本地日历提醒、后台驻留策略、本地通讯录、审查与工作台（F01–F09）。
//!
//! 本模块纯本地离线运行，零主动联网、不读系统通讯录、不修改原件、不自动变更项目生命周期或审查结论。

pub mod calendar;
pub mod contacts;
pub(crate) mod date_util;
pub mod review;
pub mod schedule;
pub mod tasks;
pub mod workbench;

#[cfg(test)]
mod contract_tests {
    use super::calendar::{CalendarSettings, CALENDAR_SETTINGS_VERSION};
    use super::review::{CommentStatus, ReviewComment, ReviewSession, REVIEW_SESSION_VERSION};
    use super::schedule::{
        compute_progress, LifecycleStatus, ProgressMode, ProgressSummary, PROGRESS_SUMMARY_VERSION,
    };
    use super::tasks::{Priority, Subtask, WorkItem, WorkItemKind, WORK_ITEM_VERSION};
    use serde_json::{json, Value};

    #[test]
    fn aligns_strictly_with_templates_work_v1_contract() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../../tests/templates-work-v1.json")).unwrap();

        // 1. workItem 契约完全一致（含双向序列化与反序列化）
        let work_item = WorkItem {
            version: WORK_ITEM_VERSION,
            id: "11111111-1111-4111-8111-111111111111".to_owned(),
            title: "复核总平面尺寸".to_owned(),
            kind: WorkItemKind::Task,
            completed: false,
            progress: 50,
            priority: Priority::High,
            due_date: Some("2026-12-31".to_owned()),
            dependencies: vec![],
            subtasks: vec![Subtask {
                title: "核对红线退距".to_owned(),
                done: true,
            }],
            start_date: None,
            weight: None,
            stage: None,
            is_milestone: false,
            linked_record_ids: vec![],
            linked_node_ids: vec![],
            attachments: vec![],
            history: vec![],
            source_evidence_id: None,
            source_action_key: None,
            source_kind: None,
            assignee_contact_id: None,
            project_id: None,
            notes: None,
        };
        assert_eq!(
            serde_json::to_value(&work_item).unwrap(),
            fixture["workItem"]
        );
        let parsed_work_item: WorkItem =
            serde_json::from_value(fixture["workItem"].clone()).unwrap();
        assert_eq!(parsed_work_item, work_item);

        // 2. progressSummary 契约完全一致
        let progress = compute_progress(
            ProgressMode::Manual,
            LifecycleStatus::InProgress,
            40,
            &[],
            &[],
            &[],
        )
        .unwrap();
        assert_eq!(progress.version, PROGRESS_SUMMARY_VERSION);
        assert_eq!(
            serde_json::to_value(&progress).unwrap(),
            fixture["progressSummary"]
        );
        let parsed_progress: ProgressSummary =
            serde_json::from_value(fixture["progressSummary"].clone()).unwrap();
        assert_eq!(parsed_progress, progress);

        // 3. calendarSettings 契约完全一致（默认配置即严格匹配 Q90 与契约样例）
        let cal_settings = CalendarSettings::default();
        assert_eq!(cal_settings.version, CALENDAR_SETTINGS_VERSION);
        assert_eq!(
            serde_json::to_value(&cal_settings).unwrap(),
            fixture["calendarSettings"]
        );
        let parsed_cal: CalendarSettings =
            serde_json::from_value(fixture["calendarSettings"].clone()).unwrap();
        assert_eq!(parsed_cal, cal_settings);

        // 4. reviewSession 契约完全一致
        let review_session = ReviewSession {
            version: REVIEW_SESSION_VERSION,
            id: "22222222-2222-4222-8222-222222222222".to_owned(),
            title: "施工图一审".to_owned(),
            stage: "施工图".to_owned(),
            submitted_snapshot_id: "33333333-3333-4333-8333-333333333333".to_owned(),
            comments: vec![ReviewComment {
                id: "44444444-4444-4444-8444-444444444444".to_owned(),
                status: CommentStatus::Returned,
                original_text: "楼梯净宽不足".to_owned(),
                anchor_record_id: "55555555-5555-4555-8555-555555555555".to_owned(),
                linked_task_ids: vec!["11111111-1111-4111-8111-111111111111".to_owned()],
                pinned_snapshot_id: None,
                anchor_location: None,
                assignee_contact_id: None,
                due_date: None,
                rounds: vec![],
            }],
            review_type: None,
            location: None,
            scheduled_at_ms: None,
            project_id: None,
            participants: vec![],
        };
        assert_eq!(
            serde_json::to_value(&review_session).unwrap(),
            fixture["reviewSession"]
        );
        let parsed_review: ReviewSession =
            serde_json::from_value(fixture["reviewSession"].clone()).unwrap();
        assert_eq!(parsed_review, review_session);

        // 防止回归字段漂移
        assert_eq!(
            json!({
                "workItem": work_item,
                "progressSummary": progress,
                "calendarSettings": cal_settings,
                "reviewSession": review_session,
            }),
            json!({
                "workItem": fixture["workItem"],
                "progressSummary": fixture["progressSummary"],
                "calendarSettings": fixture["calendarSettings"],
                "reviewSession": fixture["reviewSession"],
            })
        );
    }
}
