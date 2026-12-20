use super::*;
use crate::{graph::EdgeKind, inbox::Batch};

impl GraphPage {
    // 整批先在内存构造，再由项目存储一次发布。条目在同一画布有稳定节点 ID，
    // 若项目已落盘而工作空间事务中断，重试仅确认完全相同的内容和挂载位置。
    #[allow(clippy::too_many_arguments)]
    pub fn save_inbox(
        &self,
        scope: &ProjectScope,
        tabs: Tabs<'_>,
        cursor: &str,
        revision: &str,
        parent: Option<String>,
        batch: &Batch<'_>,
        grants: &[Grant<'_>],
    ) -> Result<()> {
        if !self.owner.can_save || batch.session != scope.session || batch.space != scope.space {
            return Err(ReadOnly);
        }
        if self.revision != revision {
            return Err(StorageChanged);
        }
        let mut drawing = self.drawing.clone();
        let mut checks = Vec::new();
        for (id, format, content, origin) in batch.records() {
            let subject = if let Some((root, record, evidence)) = origin {
                let grant = grants
                    .iter()
                    .find(|g| g.files.is_some_and(|f| f.root_key() == root))
                    .ok_or(IdentityChanged)?;
                let source = self.sources.get(grant.cursor).ok_or(IdentityChanged)?;
                let candidate = source
                    .candidates(grant.files)
                    .find(|c| {
                        c.subject.evidence.as_deref() == Some(evidence)
                            && c.record.is_some_and(|r| {
                                r.entry.id == record || r.space_ids().any(|id| id == record)
                            })
                    })
                    .ok_or(IdentityChanged)?;
                if !candidate.valid(grant.files) {
                    return Err(IdentityChanged);
                }
                // 重试保留收集时的主体编号。重连后的首选别名可能与它不同。
                let mut subject = candidate.subject.clone();
                subject.id = record.to_owned();
                checks.push((candidate, grant));
                Some(subject)
            } else {
                None
            };
            let digest = Sha256::new()
                .chain_update(b"inbox/node/v1")
                .chain_update(&scope.space)
                .chain_update(&self.canvas)
                .chain_update(id)
                .finalize();
            let stable = Uuid::from_slice(&digest[..16])
                .map_err(|_| InvalidProject)?
                .to_string();
            let mut added = Drawing::default();
            // 复用 B10 的附件解析和主题校验，避免另开一种可写入画布的内容格式。
            if let Some(ref parent) = parent {
                added.nodes.push(
                    self.drawing
                        .nodes
                        .iter()
                        .find(|n| &n.id == parent)
                        .ok_or(InvalidProject)?
                        .clone(),
                );
            }
            added.apply(
                Edit::Capture {
                    parent: parent.clone(),
                    format,
                    content: content.to_owned(),
                },
                subject,
            )?;
            let mut node = added.nodes.pop().ok_or(InvalidProject)?;
            node.id = stable.clone();
            if let Some(existing) = drawing.nodes.iter().find(|n| n.id == stable) {
                let parents = drawing
                    .edges
                    .iter()
                    .filter(|e| e.kind == EdgeKind::Hierarchy && e.to == stable)
                    .map(|e| &e.from);
                if existing != &node || !parents.eq(parent.iter()) {
                    return Err(StorageChanged);
                }
                continue;
            }
            drawing.nodes.push(node);
            if let Some(mut edge) = added.edges.pop() {
                edge.to = stable;
                drawing.edges.push(edge);
            }
        }
        drawing.validate()?;
        if drawing == self.drawing {
            return Ok(());
        }
        scope.edit_canvases(
            cursor,
            tabs,
            &self.owner.owner_revision,
            |canvases| {
                canvases
                    .iter_mut()
                    .find(|c| c.id == self.canvas)
                    .ok_or(StorageChanged)?
                    .drawing = drawing;
                Ok(())
            },
            || {
                if !checks.is_empty() {
                    let fresh = scope.graph_page(cursor, tabs, &self.canvas)?;
                    for (item, grant) in &checks {
                        if fresh
                            .sources
                            .get(grant.cursor)
                            .is_none_or(|s| s.scope != item.subject.source)
                            || !item.valid(grant.files)
                            || fresh.owner.revision != self.owner.revision
                        {
                            return Err(IdentityChanged);
                        }
                    }
                }
                Ok(())
            },
        )
    }
}
