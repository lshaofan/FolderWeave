use super::*;

#[derive(Debug, Serialize, Deserialize)]
#[serde(
    tag = "op",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Input {
    Capture {
        format: CaptureFormat,
        content: String,
    },
    Source {
        selections: Vec<Selection>,
    },
    Ignore {
        ids: Vec<String>,
    },
    Restore {
        ids: Vec<String>,
    },
    Reference {
        project_id: String,
        topic_key: String,
        items: Vec<Choice>,
        x: i32,
        y: i32,
    },
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Choice {
    id: String,
    catalog_revision: Option<String>,
}

fn checked_ids<'a>(ids: impl Iterator<Item = &'a String>) -> Result<BTreeSet<&'a String>> {
    let mut unique = BTreeSet::new();
    for id in ids {
        if !unique.insert(id) || unique.len() > BATCH {
            return Err(invalid());
        }
    }
    if unique.is_empty() {
        return Err(invalid());
    }
    Ok(unique)
}

fn select(target: TodoTarget, revision: &str) -> Selection {
    Selection {
        target,
        catalog_revision: revision.to_owned(),
        confirmed_reference: false,
        version_preview: false,
    }
}
impl Input {
    fn selections(&self, state: &HubState) -> Result<Vec<Selection>> {
        let mut result = Vec::new();
        match self {
            Self::Source { selections } => {
                checked_ids(selections.iter().map(|s| &s.target.stable_id))?;
                result = selections.clone();
            }
            Self::Reference {
                project_id,
                topic_key,
                items,
                ..
            } => {
                let ids = checked_ids(items.iter().map(|c| &c.id))?;
                for id in &ids {
                    transfer::check_inbox_claim(&state.transfers, id, None)?;
                }
                let mut state = state.clone();
                state.project_collection(Some(&ids));
                let p = unique_target(state.projects.iter().filter(|p| p.id == *project_id))?;
                if !p
                    .canvas_meta
                    .topics
                    .iter()
                    .any(|t| format!("topic:{}", t.id) == *topic_key)
                    && !p
                        .canvas_meta
                        .free_cards
                        .iter()
                        .any(|t| t.kind == "topic" && format!("card:{}", t.id) == *topic_key)
                {
                    return Err(invalid());
                }
                for choice in items {
                    let row = unique_target(
                        state
                            .collection
                            .iter()
                            .filter(|i| i.id == choice.id && i.state == State::Pending),
                    )?;
                    if let Body::Source { target, .. } = &row.body {
                        let rev = choice.catalog_revision.as_deref().ok_or_else(invalid)?;
                        result.push(select(target.clone(), rev));
                        let destination =
                            row.body.destination(&state, p)?.ok_or_else(unavailable)?;
                        if destination != *target {
                            result.push(select(destination, rev));
                        }
                    } else if choice.catalog_revision.is_some() {
                        return Err(invalid());
                    }
                }
            }
            _ => {}
        }
        Ok(result)
    }
}

impl Desktop {
    pub fn hub_inbox_edit(&self, s: &str, input: Input, guard: HubWriteGuard) -> Result<HubState> {
        self.collection_edit(s, input, guard, None)
    }
    pub(super) fn collection_edit(
        &self,
        s: &str,
        input: Input,
        guard: HubWriteGuard,
        watch: Option<Uuid>,
    ) -> Result<HubState> {
        self.guarded_hub_write_while(
            s,
            guard,
            ("inbox.edit", watch),
            input,
            |state, input| input.selections(state),
            |state, input, pending| {
                pending.watch = watch.map(Change::Arrived);
                let mut project = None;
                let mut records = BTreeMap::new();
                for proof in &pending.proofs {
                    records.extend(proof.collection_records(&state.prefs.file_display)?);
                }
                let before = state.collection.len();
                let adding = matches!(input, Input::Capture { .. } | Input::Source { .. });
                let reason = match input {
                    Input::Capture { format, content } => {
                        if matches!(format, CaptureFormat::File | CaptureFormat::Folder) {
                            return Err(invalid());
                        }
                        let validated = format
                            .validated_content(content.clone())
                            .ok_or_else(invalid)?;
                        let id = Uuid::new_v4().to_string();
                        let body = if matches!(format, CaptureFormat::Png | CaptureFormat::Jpeg) {
                            let image = ImageScope {
                                root: &self.root,
                                space: &state.space_id,
                                project: "@inbox",
                                card: &id,
                            }
                            .stage(&validated)
                            .map_err(|_| WorkspaceError::StorageError)?;
                            let attachment_id = image.id().to_owned();
                            pending.images.push(image);
                            Body::Image {
                                format,
                                attachment_id,
                                bytes: validated.len(),
                            }
                        } else {
                            Body::Capture { format, content }
                        };
                        state.collection.push(Record {
                            id,
                            state: State::Pending,
                            added_at: now_ms(),
                            body,
                            placed: None,
                            placement_identity: None,
                            legacy_project: None,
                        });
                        "inbox.captured"
                    }
                    Input::Source { selections } => {
                        let mut added = false;
                        for selection in selections {
                            let t = selection.target;
                            let record = records.get(&t.stable_id).ok_or_else(unavailable)?;
                            added |= state.add_source(t, record, watch.is_none())?;
                        }
                        if !added {
                            return Err(Error::Query {
                                code: "DUPLICATE_SOURCE",
                            });
                        }
                        "inbox.collected"
                    }
                    Input::Ignore { ref ids } | Input::Restore { ref ids } => {
                        let ignored = matches!(input, Input::Ignore { .. });
                        let selected = checked_ids(ids.iter())?;
                        state.project_collection(Some(&selected));
                        for id in selected {
                            transfer::check_inbox_claim(&state.transfers, id, None)?;
                            let row =
                                unique_target(state.collection.iter_mut().filter(|r| &r.id == id))?;
                            if row.state
                                != if ignored {
                                    State::Pending
                                } else {
                                    State::Ignored
                                }
                            {
                                return Err(invalid());
                            }
                            row.state = if ignored {
                                State::Ignored
                            } else {
                                State::Pending
                            };
                        }
                        if ignored {
                            "inbox.ignored"
                        } else {
                            "inbox.restored"
                        }
                    }
                    Input::Reference {
                        project_id,
                        topic_key,
                        items,
                        x,
                        y,
                    } => {
                        state.project_collection(Some(&checked_ids(items.iter().map(|c| &c.id))?));
                        let p =
                            unique_target(state.projects.iter().filter(|p| p.id == project_id))?;
                        let mut meta = p.canvas_meta.clone();
                        let mut placed = BTreeMap::new();
                        for (index, choice) in items.iter().enumerate() {
                            let row = unique_target(
                                state
                                    .collection
                                    .iter()
                                    .filter(|i| i.id == choice.id && i.state == State::Pending),
                            )?;
                            let card_id = format!("inbox-{}", Uuid::new_v4());
                            let mut card = HubCanvasFreeCard {
                                id: card_id.clone(),
                                x: x.saturating_add((index % 4) as i32 * 260),
                                y: y.saturating_add((index / 4) as i32 * 160),
                                created_at: now_ms(),
                                ..Default::default()
                            };
                            match &row.body {
                                Body::Source {
                                    target,
                                    record,
                                    root,
                                } => {
                                    let dest =
                                        row.body.destination(state, p)?.ok_or_else(unavailable)?;
                                    let source =
                                        records.get(&target.stable_id).ok_or_else(unavailable)?;
                                    if (record != source.id && !source.aliases.contains(record))
                                        || !records
                                            .get(&dest.stable_id)
                                            .is_some_and(|d| d.id == source.id)
                                    {
                                        return Err(unavailable());
                                    }
                                    // 将当前唯一项目编号交给画布，旧的本机编号只用于核对来源。
                                    let dest = target_for(
                                        &state.space_id,
                                        &dest.project_id,
                                        &dest.folder_id,
                                        dest.kind,
                                        root,
                                        source.id,
                                    )?;
                                    card.kind = "reference".into();
                                    card.reference = Some(canvas::Endpoint {
                                        target: dest,
                                        catalog_revision: choice.catalog_revision.clone(),
                                    });
                                    card.topic_key = Some(topic_key.clone());
                                }
                                Body::Image {
                                    format,
                                    attachment_id,
                                    bytes,
                                } => {
                                    let data = ImageScope {
                                        root: &self.root,
                                        space: &state.space_id,
                                        project: "@inbox",
                                        card: &row.id,
                                    }
                                    .read(attachment_id)
                                    .map_err(|_| unavailable())?;
                                    if data.len() != *bytes {
                                        return Err(unavailable());
                                    }
                                    card.kind = "image".into();
                                    let mime = if *format == CaptureFormat::Png {
                                        "png"
                                    } else {
                                        "jpeg"
                                    };
                                    card.image_data_url = Some(format!(
                                        "data:image/{mime};base64,{}",
                                        BASE64_STANDARD.encode(data)
                                    ));
                                }
                                Body::Capture { format, content } => {
                                    card.kind = if *format == CaptureFormat::Link {
                                        "url"
                                    } else {
                                        "text"
                                    }
                                    .into();
                                    card.content = content.clone();
                                }
                            }
                            if card.reference.is_none() {
                                meta.links.push(HubCanvasLink {
                                    id: Uuid::new_v4().to_string(),
                                    from_key: topic_key.clone(),
                                    to_key: format!("card:{card_id}"),
                                    ..Default::default()
                                });
                            }
                            meta.free_cards.push(card);
                            placed.insert(
                                row.id.clone(),
                                Placement {
                                    project_id: project_id.clone(),
                                    topic_key: topic_key.clone(),
                                    card_id,
                                },
                            );
                        }
                        meta.selections(state, &project_id)?;
                        self.prepare_images(state, &project_id, &mut meta, &mut pending.images)?;
                        pending
                            .history
                            .advance(self, s, state, &project_id, &mut meta)?;
                        let p = unique_target(
                            state.projects.iter_mut().filter(|p| p.id == project_id),
                        )?;
                        p.canvas_meta = meta;
                        p.updated_at = now_ms();
                        for row in &mut state.collection {
                            if let Some(place) = placed.remove(&row.id) {
                                row.placement_identity =
                                    Some(place.identity(&p.canvas_meta).ok_or_else(invalid)?);
                                row.placed = Some(place);
                                row.state = State::Classified;
                            }
                        }
                        project = Some(project_id);
                        "inbox.referenced"
                    }
                };
                if adding && state.collection.len() > before && state.projected_count() > LIMIT {
                    return Err(too_many());
                }
                Ok(Some(activity::Change {
                    object_kind: "inbox",
                    object_id: Uuid::new_v4().to_string(),
                    project_id: project,
                    reason,
                }))
            },
        )
    }
}
