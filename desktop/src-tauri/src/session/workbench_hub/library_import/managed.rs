//! 受托副本使用交付目录的同卷独占发布。回执持久化前中断时，须重选相同两根并复核整批证明。
use super::*;
use weave_app::browser::DeliveryFailure;

#[derive(Deserialize, Serialize)]
struct Journal {
    batch: String,
    proof: PackageProof,
    // 旧日志没有暂存凭据，不能将失踪的已发布目录当作未发布。
    #[serde(default)]
    phase: Phase,
}
#[derive(Default, Deserialize, Serialize)]
enum Phase {
    Ready(String),
    #[default]
    Published,
}

#[cfg(test)]
thread_local! {pub(super) static STOP_AFTER_PUBLISH:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}

#[cfg(test)]
pub(super) enum ReadyFault {
    Interrupt,
    RejectJournal,
    Reject,
    FailAfterReturn,
}
#[cfg(test)]
thread_local! {pub(super) static READY_FAULT:std::cell::Cell<Option<ReadyFault>>=const{std::cell::Cell::new(None)};}
fn entry_name(index: usize, original: &str) -> String {
    let name = format!("{index:03}-{original}");
    if weave_app::file_ops::validate_entry_name(&name).is_ok() {
        return name;
    }
    let extension = Path::new(original)
        .extension()
        .and_then(|x| x.to_str())
        .filter(|x| x.len() <= 32 && x.bytes().all(|c| c.is_ascii_alphanumeric()))
        .unwrap_or("bin");
    format!("{index:03}-资料.{extension}")
}

fn match_members(
    todo: &BTreeMap<String, Vec<Source>>,
    proof: &PackageProof,
) -> Result<BTreeMap<String, String>> {
    // 重试时主项甚至可能改变整批编号。按已核验回执的内容和原始文件名
    // 一一对应回资料组，不使用本轮选中的名称重建历史映射。
    let mismatch = || fault("MANAGED_COPY_CHANGED");
    let members = proof
        .directory_members()
        .filter(|m| m.len() == todo.len())
        .ok_or_else(mismatch)?;
    let mut matched = BTreeMap::new();
    for (index, (name, stamp)) in members.iter().enumerate() {
        let id = unique_target(todo.iter().filter_map(|(id, group)| {
            group
                .iter()
                .any(|file| {
                    stamp.matches_snapshot(&file.digest, file.size)
                        && file
                            .parts
                            .last()
                            .is_some_and(|part| entry_name(index + 1, part) == *name)
                })
                .then_some(id)
        }))
        .map_err(|_| mismatch())?;
        if matched.insert(id.clone(), name.clone()).is_some() {
            return Err(mismatch());
        }
    }
    Ok(matched)
}

fn publish_error(error: DeliveryFailure) -> Error {
    match error {
        DeliveryFailure::NotPublished(e) => e.into(),
        DeliveryFailure::StagingRemains => fault("LIBRARY_STAGING_REMAINS"),
        DeliveryFailure::OutputUnrecorded => fault("LIBRARY_OUTPUT_UNRECORDED"),
    }
}

impl Desktop {
    pub(super) fn publish_managed(
        &self,
        st: &mut HubState,
        paths: &mut BTreeMap<String, PathBuf>,
        source: &Grant,
        dest: &Grant,
        todo: BTreeMap<String, Vec<Source>>,
    ) -> Result<()> {
        let dir = open_destination(&dest.path, &dest.key, Arc::new(|| true))?;
        let bound = || {
            open_destination(&dest.path, &dest.key, Arc::new(|| true)).is_ok()
                && Browser::probe_root(&source.path).is_ok_and(|key| key == source.key)
        };
        // 主项决定首次命名，整组来源才决定是否是同一次托管。扫描重新生成的
        // 行号、资料 ID 与重复项勾选顺序均不得改变恢复键。
        let mut sources: Vec<_> = todo.values().flatten().collect();
        sources.sort_by(|a, b| a.parts.cmp(&b.parts));
        let signature = weave_app::sha256_hex(
            &serde_json::to_vec(&(&st.space_id, &dest.key, &source.key, sources))
                .map_err(|_| invalid())?,
        );
        let journal = self
            .root
            .join("hub-library-imports")
            .join(format!("{signature}.json"));
        let prior = match fs::read(&journal) {
            Ok(bytes) => Some(
                serde_json::from_slice::<Journal>(&bytes)
                    .map_err(|_| WorkspaceError::StorageError)?,
            ),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(_) => return Err(WorkspaceError::StorageError.into()),
        };
        let pending = prior.filter(|p| !st.library_import.proofs.contains_key(&p.batch));
        let (receipt, members) = if let Some(prior) = pending {
            let mismatch = || fault("MANAGED_COPY_CHANGED");
            let batch_id = prior
                .batch
                .strip_prefix("织档资料-")
                .and_then(|id| Uuid::parse_str(id).ok())
                .ok_or_else(mismatch)?;
            if format!("织档资料-{batch_id}") != prior.batch {
                return Err(mismatch());
            }
            let members = match_members(&todo, &prior.proof)?;
            if dir.occupied(&prior.batch).map_err(|_| mismatch())? {
                dir.verify_delivery(&prior.batch, &prior.proof)
                    .map_err(|_| mismatch())?;
            } else if let Phase::Ready(stage) = &prior.phase {
                let id = Uuid::parse_str(stage).map_err(|_| mismatch())?;
                dir.resume_staged_directory(&prior.batch, id, &prior.proof, bound)
                    .map_err(|e| match e {
                        DeliveryFailure::NotPublished(_) => mismatch(),
                        other => publish_error(other),
                    })?;
            } else {
                return Err(mismatch());
            }
            (prior, members)
        } else {
            let mut files = todo
                .values()
                .map(|group| group.first().ok_or_else(invalid))
                .collect::<Result<Vec<_>>>()?;
            files.sort_by(|a, b| a.parts.cmp(&b.parts));
            let mut entries = BTreeMap::new();
            for (index, file) in files.iter().enumerate() {
                let name = entry_name(index + 1, file.parts.last().ok_or_else(invalid)?);
                let data = file
                    .read(&source.path, &source.key, || true)
                    .map_err(|_| fault("SOURCE_CHANGED"))?;
                entries.insert(name, data);
            }
            let batch = format!("织档资料-{}", Uuid::new_v4());
            // Ready 一旦持久化，失败也保留已核验的私有暂存件。先清理再回写状态
            // 会在断电时使二者都消失，无法区分未发布与外部移走的正式副本。
            let registered = std::cell::Cell::new(false);
            #[cfg(test)]
            let failure = READY_FAULT.take();
            let result = dir.publish_delivery_with_stage(
                &batch,
                &entries,
                false,
                |stage, proof| {
                    let pending = Journal {
                        batch: batch.clone(),
                        proof: proof.clone(),
                        phase: Phase::Ready(stage.into()),
                    };
                    #[cfg(test)]
                    if matches!(failure, Some(ReadyFault::RejectJournal)) {
                        return false;
                    }
                    if atomic_write_json(&journal, &pending).is_err() {
                        return false;
                    }
                    registered.set(true);
                    #[cfg(test)]
                    match failure {
                        Some(ReadyFault::Interrupt) => std::panic::panic_any(ReadyFault::Interrupt),
                        Some(ReadyFault::Reject | ReadyFault::FailAfterReturn) => return false,
                        _ => {}
                    }
                    true
                },
                bound,
                || registered.get(),
            );
            #[cfg(test)]
            if result.is_err() && matches!(failure, Some(ReadyFault::FailAfterReturn)) {
                std::panic::panic_any(ReadyFault::FailAfterReturn);
            }
            let proof = result.map_err(publish_error)?;
            let members = match_members(&todo, &proof)?;
            (
                Journal {
                    batch,
                    proof,
                    phase: Phase::Published,
                },
                members,
            )
        };
        let mut receipt = receipt;
        receipt.phase = Phase::Published;
        atomic_write_json(&journal, &receipt).map_err(|_| fault("LIBRARY_OUTPUT_UNRECORDED"))?;
        let Journal { batch, proof, .. } = receipt;
        if !bound() {
            return Err(fault("LIBRARY_OUTPUT_UNRECORDED"));
        }
        #[cfg(test)]
        if STOP_AFTER_PUBLISH.replace(false) {
            return Err(fault("LIBRARY_OUTPUT_UNRECORDED"));
        }
        for (id, entry) in &members {
            let record = st.library_import.records.get_mut(id).ok_or_else(stale)?;
            let path_id = dest.entry(id);
            paths.insert(path_id.clone(), dest.path.clone());
            record.managed = Some(Managed {
                path_id,
                key: dest.key.clone(),
                name: dest.name.clone(),
                proof_id: batch.clone(),
                batch: batch.clone(),
                entry: entry.clone(),
            });
            let item = st
                .library_items
                .iter_mut()
                .find(|i| i.id == *id)
                .ok_or_else(stale)?;
            item.storage_mode = "managed_copy".into();
        }
        st.library_import.proofs.insert(batch, proof);
        Ok(())
    }
}
