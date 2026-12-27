use super::*;
impl Desktop {
    /// 文件夹预览保留直接子项统计、类型计数、14 天内改动与有界递归文件总计。
    pub fn hub_project_folder_summary(
        &self,
        session: &str,
        project_id: &str,
        folder_id: &str,
        rel_path: Vec<String>,
        show_hidden: bool,
    ) -> Result<HubFolderSummaryReply> {
        let (read, permit) = self.page_read(session, project_id, folder_id)?;
        let folder_name = read.name.clone();
        let name = rel_path.last().cloned().unwrap_or(folder_name);
        let state = self.load_hub_state_raw(&read.space)?;
        let q = Query::direct(
            &state,
            project_id,
            folder_id,
            rel_path.clone(),
            show_hidden,
            None,
        );
        let mut snap = Snapshot::create(self, session, &q, read, permit, &state)?;
        let meta =
            &unique_target(state.projects.iter().filter(|p| p.id == project_id))?.canvas_meta;
        let view = snap.view(&q)?;
        let direct_folder_count = view.folder_count;
        let direct_file_count = view.file_count;
        let entries_reply = view.listing;
        let dir_modified_at = snap.rows.modified;

        // 有界递归统计（上限 5000 项、深度 8，不跟随符号链接）
        const MAX_WALK_NODES: usize = 5000;
        const MAX_WALK_DEPTH: usize = 8;
        let now_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let fourteen_days_ago = now_secs.saturating_sub(14 * 24 * 3600);

        let mut recursive_file_count = 0usize;
        let mut recursive_total_bytes = 0u64;
        let mut recent_14d_count = 0usize;
        let mut latest_modified_at = dir_modified_at;
        let mut walked = 0usize;
        let mut recursive_truncated = false;
        let mut cat_counts: std::collections::BTreeMap<&'static str, usize> =
            std::collections::BTreeMap::new();

        let mut stack: Vec<Vec<String>> = Vec::new();
        let mut children = std::mem::take(&mut snap.rows.entries);
        let mut current = rel_path.clone();
        recursive_truncated |= !snap.rows.complete;
        loop {
            for entry in children {
                snap.permit.check()?;
                if walked >= MAX_WALK_NODES {
                    recursive_truncated = true;
                    break;
                }
                walked += 1;
                if entry.folder {
                    if current.len() - rel_path.len() >= MAX_WALK_DEPTH {
                        recursive_truncated = true;
                    } else {
                        let mut next = current.clone();
                        next.push(entry.name);
                        stack.push(next);
                    }
                    continue;
                }
                recursive_file_count += 1;
                recursive_total_bytes = recursive_total_bytes.saturating_add(entry.size);
                if let Some(secs) = entry.modified {
                    recent_14d_count += usize::from(secs >= fourteen_days_ago);
                    latest_modified_at = latest_modified_at.max(Some(secs));
                }
                *cat_counts
                    .entry(classify_preview_category(&ext(&entry)))
                    .or_insert(0) += 1;
            }
            let Some(next) = stack.pop() else {
                break;
            };
            if walked >= MAX_WALK_NODES {
                recursive_truncated = true;
                break;
            }
            current = next;
            #[cfg(test)]
            tests::stage(tests::Stage::Walk);
            children = match snap.dir.read_while(
                &current,
                MAX_WALK_NODES - walked,
                |path, n, d| visible(&snap.read, meta, show_hidden, path, n, d),
                |_| true,
                || snap.permit.active(),
            ) {
                Ok(rows) => {
                    recursive_truncated |= !rows.complete;
                    rows.entries
                }
                Err(weave_app::browser::catalog::CatalogError::Browse(_)) => {
                    recursive_truncated = true;
                    Vec::new()
                }
                Err(e) => return Err(e.into()),
            };
        }
        let order = [
            "image",
            "pdf",
            "document",
            "spreadsheet",
            "presentation",
            "cad",
            "video",
            "audio",
            "archive",
            "code",
            "other",
        ];
        let mut type_counts = Vec::new();
        for cat in order {
            if let Some(&count) = cat_counts.get(cat) {
                if count > 0 {
                    type_counts.push(HubFolderTypeCount {
                        category: cat.to_owned(),
                        count,
                    });
                }
            }
        }

        snap.dir
            .verify_descendants_with(|| {
                #[cfg(test)]
                tests::stage(tests::Stage::Verify);
                snap.permit.active()
            })
            .map_err(|e| {
                if e == CatalogError::Cancelled {
                    e.into()
                } else {
                    stale()
                }
            })?;
        let mut inner = snap.finish(self)?;
        if self.load_hub_state_raw(&q.space_id)?.revision != q.expected_revision {
            return Err(stale());
        }
        snap.dir
            .verify(inner.store()?, session)
            .map_err(|_| stale())?;
        Ok(HubFolderSummaryReply {
            folder_id: folder_id.to_owned(),
            rel_path,
            name,
            modified_at: latest_modified_at,
            direct_folder_count,
            direct_file_count,
            recursive_file_count,
            recursive_total_bytes,
            recursive_truncated,
            recent_14d_count,
            type_counts,
            entries: entries_reply.entries,
            total_count: entries_reply.total_count,
            truncated: entries_reply.truncated,
        })
    }
}
