use super::*;
#[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
type FaultHook = std::cell::RefCell<Option<Box<dyn FnOnce(&Path)>>>;
#[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
thread_local! {
    pub(super) static AFTER_READY:FaultHook=const{std::cell::RefCell::new(None)};
    pub(super) static AFTER_PUBLISH:FaultHook=const{std::cell::RefCell::new(None)};
}

impl Prepared {
    fn manifest(&mut self, q: &Query, created_at: u64) -> Result<Vec<Sent>> {
        let mut sent = Vec::new();
        let mut rows = Vec::new();
        let mut sums = String::new();
        let mut signoff = String::from("\u{feff}文件名,字节数,SHA256,签收人,签收日期\r\n");
        for x in &self.preview.items {
            let name = x.output_name.as_ref().ok_or_else(invalid)?;
            let hash = x.sha256.as_ref().ok_or_else(invalid)?;
            let size = x.size.ok_or_else(invalid)?;
            sums.push_str(&format!("{hash}  {name}\n"));
            signoff.push_str(&format!(
                "\"{}\",{size},{hash},,\r\n",
                name.replace('"', "\"\"")
            ));
            rows.push(serde_json::json!({"name":name,"size":size,"sha256":hash}));
            sent.push(Sent {
                target: TodoTarget {
                    space_id: q.space_id.clone(),
                    project_id: q.project_id.clone(),
                    folder_id: x.folder_id.clone(),
                    stable_id: x.stable_id.clone(),
                    kind: TargetKind::File,
                },
                output_name: name.clone(),
                size,
                sha256: hash.clone(),
                group_id: x.group_id.clone(),
                final_id: x.final_id.clone(),
            });
        }
        let mut manifest = serde_json::json!({"createdAt":created_at,"items":rows});
        if let Some(at) = self.baseline {
            manifest["baselineCreatedAt"] = serde_json::json!(at);
        }
        let data =
            serde_json::to_vec_pretty(&manifest).map_err(|_| WorkspaceError::StorageError)?;
        let [manifest, checks, csv] = source::EXTRA;
        self.entries.insert(manifest.into(), data);
        self.entries.insert(checks.into(), sums.into_bytes());
        self.entries.insert(csv.into(), signoff.into_bytes());
        Ok(sent)
    }
    fn recheck(&self, q: &Query, state: &HubState, inner: &mut Inner, s: &str) -> Result<()> {
        for root in self.roots.values() {
            root.recheck(inner, s)?;
        }
        for x in &self.preview.items {
            let root = &self.roots[&x.folder_id];
            let target = TodoTarget {
                space_id: q.space_id.clone(),
                project_id: q.project_id.clone(),
                folder_id: x.folder_id.clone(),
                kind: TargetKind::File,
                stable_id: x.stable_id.clone(),
            };
            let row = root.resolve(&target)?.ok_or_else(stale)?;
            let (proof, data) = root.read(state, row)?;
            if proof != x.proof || x.sha256.as_ref() != Some(&sha256_hex(&data)) {
                return Err(stale());
            }
        }
        if self.roots[&q.destination.target.folder_id]
            .dir(&self.dest_path)?
            .key()
            != self.dest.key()
        {
            return Err(stale());
        }
        Ok(())
    }
}

impl Desktop {
    pub fn hub_delivery_apply(
        &self,
        s: &str,
        id: &str,
        confirmed: bool,
        ack: bool,
        guard: HubWriteGuard,
    ) -> Result<HubState> {
        if !confirmed
            || Uuid::parse_str(id).is_err()
            || guard.operation_id.is_empty()
            || guard.operation_id.len() > 128
            || !guard
                .operation_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_:.".contains(&b))
        {
            return Err(invalid());
        }
        let hash = digest((
            "delivery",
            &guard.space_id,
            guard.expected_revision,
            id,
            confirmed,
            ack,
        ))?;
        let mut prepared = None;
        let (mut inner, mut state, paths, issued, mut plan) = loop {
            let (mut inner, space) = self.active_space_for_write(s)?;
            if space != guard.space_id {
                return Err(WorkspaceError::StaleSession.into());
            }
            let state = self.load_hub_state_raw(&space)?;
            let paths = self.load_private_paths(&space)?;
            if state
                .transfers
                .values()
                .any(|b| b.reserves(&guard.operation_id))
            {
                return Err(fault("OPERATION_CONFLICT"));
            }
            if let Some(prior) = state.operations.get(&guard.operation_id) {
                if prior.request_sha256 != hash {
                    return Err(fault("OPERATION_CONFLICT"));
                }
                return Ok(self.hydrate_state(state, &paths));
            }
            if state.revision != guard.expected_revision {
                return Err(stale());
            }
            let issue = inner
                .window(&self.label)?
                .delivery_preview
                .as_ref()
                .filter(|v| {
                    v.preview.preview_id == id
                        && v.query.expected_revision == state.revision
                        && v.query.space_id == space
                })
                .cloned()
                .ok_or_else(stale)?;
            if !issue.preview.can_apply {
                return Err(fault("DELIVERY_BLOCKED"));
            }
            if !issue.preview.risks.is_empty() && !ack {
                return Err(fault("RISK_ACK_REQUIRED"));
            }
            if let Some(plan) = prepared {
                break (inner, state, paths, issue, plan);
            }
            drop(inner);
            prepared = Some(self.prepare_delivery_package(s, &issue.query, id.to_owned())?);
        };
        if plan.preview != issued.preview {
            return Err(stale());
        }
        plan.validate(self, s, &mut inner)?;
        let q = &issued.query;
        let created_at = now_ms();
        let items = plan.manifest(q, created_at)?;
        let summary = Summary {
            delivery_id: id.into(),
            project_id: q.project_id.clone(),
            recipient: q.recipient.clone(),
            purpose: q.purpose.clone(),
            notes: q.notes.clone(),
            mode: q.mode,
            output_name: plan.preview.output_name.clone(),
            created_at,
            count: items.len(),
        };
        let path = self.hub_state_path(&state.space_id);
        let mut staged = None;
        let mut problem = None;
        // 先写工作台临时副本，只有交付件排他发布并逐字节核对成功才发布回执。
        let bound = || {
            plan.roots[&q.destination.target.folder_id]
                .dir(&plan.dest_path)
                .is_ok_and(|current| current.key() == plan.dest.key())
        };
        let result = plan.dest.publish_delivery(
            &plan.preview.output_name,
            &plan.entries,
            q.mode == OutputMode::Zip,
            |proof| {
                let ready = || -> Result<PathBuf> {
                    plan.recheck(q, &state, &mut inner, s)?;
                    plan.peers.validate(self, s, &mut inner)?;
                    let p = unique_target(state.projects.iter().filter(|p| p.id == q.project_id))?;
                    let mut snapshot = activity::Snapshot::new(
                        p,
                        state.revision + 1,
                        activity::Kind::Delivery,
                        "delivery.created",
                        "delivery",
                        id,
                        &summary.output_name,
                    );
                    snapshot.event.at = summary.created_at;
                    snapshot.roots.push(q.destination.target.folder_id.clone());
                    state.timeline.push(snapshot);
                    state.deliveries.insert(
                        id.into(),
                        Record {
                            summary,
                            destination: q.destination.target.clone(),
                            destination_key: plan.preview.destination_key.clone(),
                            package: proof.clone(),
                            items,
                        },
                    );
                    state.operations.insert(
                        guard.operation_id,
                        HubWriteReceipt {
                            request_sha256: hash,
                            revision: state.revision + 1,
                        },
                    );
                    stage_bytes(&path, &self.encode_next_hub_state(&mut state)?)
                };
                match ready() {
                    Ok(p) => {
                        #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
                        if let Some(hook) = AFTER_READY.take() {
                            hook(&p);
                        }
                        staged = Some(p);
                        true
                    }
                    Err(e) => {
                        problem = Some(e);
                        false
                    }
                }
            },
            bound,
        );
        if let Err(e) = result {
            use weave_app::browser::DeliveryFailure;
            if let Some(p) = staged {
                let _ = fs::remove_file(p);
            }
            return Err(match e {
                DeliveryFailure::NotPublished(e) => problem.unwrap_or_else(|| e.into()),
                DeliveryFailure::StagingRemains => fault("DELIVERY_STAGING_REMAINS"),
                DeliveryFailure::OutputUnrecorded => fault("DELIVERY_OUTPUT_UNRECORDED"),
            });
        }
        let tmp = staged.ok_or(WorkspaceError::StorageError)?;
        #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
        if let Some(hook) = AFTER_PUBLISH.take() {
            hook(&tmp);
        }
        if !bound() {
            let _ = fs::remove_file(tmp);
            return Err(fault("DELIVERY_OUTPUT_UNRECORDED"));
        }
        publish_staged(tmp, &path).map_err(|_| fault("DELIVERY_OUTPUT_UNRECORDED"))?;
        inner.clear_folder_pages();
        Ok(self.hydrate_state(state, &paths))
    }
}
