use super::*;
use timeline::{Event, Query};
use weave_app::work::review::CommentStatus;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReviewQuery {
    space_id: String,
    project_id: String,
    expected_revision: u64,
    event_id: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    title: String,
    stage: String,
    submitted_snapshot_id: String,
    round: u32,
}

impl Desktop {
    // 只有实际保存的处理轮次可作历史，不能用计划开会日期代替处理时间。
    pub(in crate::session::workbench_hub) fn review_events(
        &self,
        st: &HubState,
        p: &HubProject,
    ) -> Result<Vec<(Event, Review)>> {
        let sessions = self.saved_contact_reviews(&st.space_id)?;
        let mut counts = BTreeMap::new();
        for r in sessions
            .iter()
            .filter(|v| v.project_id.as_ref() == Some(&p.id))
        {
            *counts.entry(&r.id).or_insert(0usize) += 1;
        }
        let mut out = Vec::new();
        let mut emitted = BTreeSet::new();
        for r in sessions
            .iter()
            .filter(|v| v.project_id.as_ref() == Some(&p.id) && counts.get(&v.id) == Some(&1))
        {
            let mut unique = BTreeSet::new();
            let duplicate: BTreeSet<_> = r
                .comments
                .iter()
                .filter_map(|c| (!unique.insert(&c.id)).then_some(&c.id))
                .collect();
            for c in &r.comments {
                if duplicate.contains(&c.id) {
                    continue;
                }
                let basis = c
                    .pinned_snapshot_id
                    .as_ref()
                    .unwrap_or(&r.submitted_snapshot_id);
                for round in &c.rounds {
                    if round.at_ms == 0 || round.at_ms < p.created_at || round.at_ms > now_ms() {
                        continue;
                    }
                    let id = weave_app::sha256_hex(
                        &serde_json::to_vec(&(
                            &p.id,
                            p.created_at,
                            &r.id,
                            basis,
                            &c.id,
                            round.round,
                            round.at_ms,
                        ))
                        .map_err(|_| WorkspaceError::StorageError)?,
                    );
                    if !emitted.insert(id.clone()) {
                        continue;
                    }
                    let mut event = Snapshot::new(
                        p,
                        0,
                        Kind::Review,
                        "review.round",
                        "review",
                        &r.id,
                        &r.title,
                    )
                    .event;
                    event.id = id;
                    event.revision = None;
                    event.version_id = Some(basis.clone());
                    event.at = round.at_ms;
                    event.date = weave_app::library::local_date_ms(round.at_ms)
                        .ok_or(WorkspaceError::StorageError)?;
                    let label = match round.to_status {
                        CommentStatus::Raised => "提出",
                        CommentStatus::Pending => "待处理",
                        CommentStatus::InProgress => "处理中",
                        CommentStatus::PendingReview => "待复审",
                        CommentStatus::Resolved => "已解决",
                        CommentStatus::Returned => "退回",
                    };
                    event.reason = format!("第 {} 轮 · {label}", round.round);
                    out.push((
                        event,
                        Review {
                            title: r.title.clone(),
                            stage: r.stage.clone(),
                            submitted_snapshot_id: basis.clone(),
                            round: round.round,
                        },
                    ));
                }
            }
        }
        Ok(out)
    }
    pub fn hub_activity_review_read(&self, s: &str, q: ReviewQuery) -> Result<Review> {
        let mut inner = self.active(s)?;
        let query = Query {
            space_id: q.space_id,
            expected_revision: q.expected_revision,
            project_id: q.project_id,
            from: None,
            to: None,
            kinds: vec![Kind::Review],
        };
        let st = query.state(self, &mut inner)?;
        let p = unique_target(st.projects.iter().filter(|p| p.id == query.project_id))?;
        unique_target(
            self.review_events(&st, p)?
                .into_iter()
                .filter(|(e, _)| e.id == q.event_id),
        )
        .map(|(_, r)| r)
    }
}
