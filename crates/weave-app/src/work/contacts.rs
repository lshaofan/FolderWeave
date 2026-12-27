//! F05 本地通讯录（Q91）。
//!
//! - 仅用于本机项目、文件、任务和评审角色指派与检索，绝不读取系统通讯录，绝不联网发送通知。
//! - 支持工作空间隔离查询与脱敏导出（不泄露电话、邮箱、微信等联系方式）。
//! - 支持标准 CSV（RFC 4180 引号转义 + UTF-8 中文）与 vCard（`.vcf`）离线双向导入导出。

use crate::project::ProjectError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

const MAX_NAME_CHARS: usize = 120;

/// 本地联系人记录。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Contact {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub org: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wechat: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub custom_fields: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub roles: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub linked_project_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub linked_record_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_id: Option<String>,
}

/// 脱敏联系人视图：用于对外预览、画布或脱敏导出，严格剥离联系方式与自定义敏感字段。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RedactedContact {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub org: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub roles: Vec<String>,
}

/// 本地联系人指派记录（仅本机元数据，不触发任何通知发送）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalAssignment {
    pub contact_id: String,
    pub display_name: String,
    pub role: String,
    pub target_id: String,
}

impl Contact {
    pub fn new(name: impl Into<String>) -> Result<Self, ProjectError> {
        let name = validate_contact_name(&name.into())?;
        Ok(Self {
            id: Uuid::new_v4().to_string(),
            name,
            org: None,
            title: None,
            phone: None,
            email: None,
            wechat: None,
            group: None,
            tags: Vec::new(),
            custom_fields: BTreeMap::new(),
            roles: Vec::new(),
            linked_project_ids: Vec::new(),
            linked_record_ids: Vec::new(),
            workspace_id: None,
        })
    }

    pub fn validate(&self) -> Result<(), ProjectError> {
        if self.id.trim().is_empty() {
            return Err(ProjectError::InvalidMetadata);
        }
        validate_contact_name(&self.name)?;
        Ok(())
    }

    /// 导出脱敏视图（移除电话、邮箱、微信与自定义字段）。
    pub fn redacted(&self) -> RedactedContact {
        // 录入者可能把电话、邮件、路径或私有属性误填在公开列。整列隐藏，避免泄漏片段。
        let visible = |v: &str| {
            !v.contains(['@', '＠', '/', '\\', '／', '＼'])
                && v.chars().filter(|c| c.is_numeric()).count() < 6
                && !self
                    .phone
                    .iter()
                    .chain(&self.email)
                    .chain(&self.wechat)
                    .chain(self.custom_fields.values())
                    .any(|secret| !secret.is_empty() && v.contains(secret))
        };
        let public = |value: &Option<String>| value.clone().filter(|v| visible(v));
        RedactedContact {
            id: self.id.clone(),
            name: if visible(&self.name) {
                self.name.clone()
            } else {
                "已隐藏".into()
            },
            org: public(&self.org),
            title: public(&self.title),
            group: public(&self.group),
            roles: self.roles.iter().filter(|r| visible(r)).cloned().collect(),
        }
    }
}

fn validate_contact_name(raw: &str) -> Result<String, ProjectError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > MAX_NAME_CHARS
        || raw.chars().any(char::is_control)
    {
        return Err(ProjectError::InvalidName);
    }
    Ok(trimmed.to_owned())
}

/// 纯本地通讯录容器，按工作空间严格隔离。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactBook {
    contacts: Vec<Contact>,
}

impl ContactBook {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, contact: Contact) -> Result<(), ProjectError> {
        contact.validate()?;
        if self.contacts.iter().any(|c| c.id == contact.id) {
            return Err(ProjectError::AlreadyExists);
        }
        self.contacts.push(contact);
        Ok(())
    }

    /// 工作台的一个通讯录快照必须整体属于一个空间，不能把外来记录混入备份。
    pub fn validate_workspace(&self, space_id: &str) -> Result<(), ProjectError> {
        let mut ids = std::collections::BTreeSet::new();
        for c in &self.contacts {
            c.validate()?;
            if c.workspace_id.as_deref() != Some(space_id) || !ids.insert(&c.id) {
                return Err(ProjectError::InvalidMetadata);
            }
        }
        Ok(())
    }

    pub fn remove_local(&mut self, space_id: &str, id: &str) -> Result<(), ProjectError> {
        let i = self
            .contacts
            .iter()
            .position(|c| c.id == id && c.workspace_id.as_deref() == Some(space_id))
            .ok_or(ProjectError::InvalidMetadata)?;
        self.contacts.remove(i);
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<&Contact> {
        self.contacts.iter().find(|c| c.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut Contact> {
        self.contacts.iter_mut().find(|c| c.id == id)
    }

    /// 仅返回指定工作空间内的联系人，切换空间绝不串空间泄露。
    pub fn list_for_workspace(&self, workspace_id: &str) -> Vec<&Contact> {
        self.contacts
            .iter()
            .filter(|c| c.workspace_id.as_deref() == Some(workspace_id))
            .collect()
    }

    /// 按工作空间内关键字本地检索（匹配姓名、单位、职位、分组、角色、标签、联系方式及自定义字段）。
    pub fn search(&self, workspace_id: &str, query: &str) -> Vec<&Contact> {
        let needle = query.trim().to_lowercase();
        self.list_for_workspace(workspace_id)
            .into_iter()
            .filter(|c| {
                if needle.is_empty() {
                    return true;
                }
                let contains = |opt: &Option<String>| {
                    opt.as_deref()
                        .is_some_and(|s| s.to_lowercase().contains(&needle))
                };
                c.name.to_lowercase().contains(&needle)
                    || contains(&c.org)
                    || contains(&c.title)
                    || contains(&c.phone)
                    || contains(&c.email)
                    || contains(&c.wechat)
                    || contains(&c.group)
                    || c.tags.iter().any(|t| t.to_lowercase().contains(&needle))
                    || c.roles.iter().any(|r| r.to_lowercase().contains(&needle))
                    || c.custom_fields.iter().any(|(k, v)| {
                        k.to_lowercase().contains(&needle) || v.to_lowercase().contains(&needle)
                    })
            })
            .collect()
    }

    /// 仅在本机建立角色指派并记录项目关联，绝不向外部发送任何消息。
    pub fn assign_local(
        &mut self,
        workspace_id: &str,
        contact_id: &str,
        target_id: &str,
        role: &str,
    ) -> Result<LocalAssignment, ProjectError> {
        let role_trimmed = role.trim();
        if role_trimmed.is_empty() || target_id.trim().is_empty() {
            return Err(ProjectError::InvalidMetadata);
        }
        let contact = self
            .contacts
            .iter_mut()
            .find(|c| c.id == contact_id && c.workspace_id.as_deref() == Some(workspace_id))
            .ok_or(ProjectError::InvalidMetadata)?;
        if !contact.roles.iter().any(|r| r == role_trimmed) {
            contact.roles.push(role_trimmed.to_owned());
        }
        if !contact.linked_project_ids.iter().any(|p| p == target_id) {
            contact.linked_project_ids.push(target_id.to_owned());
        }
        Ok(LocalAssignment {
            contact_id: contact.id.clone(),
            display_name: contact.name.clone(),
            role: role_trimmed.to_owned(),
            target_id: target_id.to_owned(),
        })
    }

    /// 导出指定空间的脱敏联系人清单。
    pub fn export_redacted_for_workspace(&self, workspace_id: &str) -> Vec<RedactedContact> {
        self.list_for_workspace(workspace_id)
            .into_iter()
            .map(Contact::redacted)
            .collect()
    }
}

const CSV_HEADER: &str = "id,name,org,title,phone,email,wechat,group,tags,roles,custom_fields";

/// RFC 4180 标准 CSV 导出（支持中文 UTF-8 与双引号/逗号/换行转义）。
pub fn export_csv(contacts: &[Contact]) -> String {
    csv_document(contacts, false)
}

/// 供表格软件直接打开的导出件，对完整单元格判断公式前缀（包含列表和自定义属性列）。
pub fn export_spreadsheet_csv(contacts: &[Contact]) -> String {
    csv_document(contacts, true)
}

fn csv_document(contacts: &[Contact], spreadsheet: bool) -> String {
    let mut out = String::from(CSV_HEADER);
    if spreadsheet {
        out.push_str(",folderweave_escaped_v1");
    }
    out.push('\n');
    for c in contacts {
        let fields = [
            c.id.as_str(),
            c.name.as_str(),
            c.org.as_deref().unwrap_or(""),
            c.title.as_deref().unwrap_or(""),
            c.phone.as_deref().unwrap_or(""),
            c.email.as_deref().unwrap_or(""),
            c.wechat.as_deref().unwrap_or(""),
            c.group.as_deref().unwrap_or(""),
        ];
        let tags = join_escaped_list(&c.tags);
        let roles = join_escaped_list(&c.roles);
        let custom = serialize_custom_fields(&c.custom_fields);

        let all_cols = [
            fields[0],
            fields[1],
            fields[2],
            fields[3],
            fields[4],
            fields[5],
            fields[6],
            fields[7],
            tags.as_str(),
            roles.as_str(),
            custom.as_str(),
        ];
        for (idx, col) in all_cols.iter().enumerate() {
            if idx > 0 {
                out.push(',');
            }
            if spreadsheet
                && col
                    .trim_start()
                    .starts_with(['\'', '=', '+', '-', '@', '＝', '＋', '－', '＠'])
            {
                out.push_str(&csv_escape_field(&format!("'{col}")));
            } else {
                out.push_str(&csv_escape_field(col));
            }
        }
        if spreadsheet {
            out.push_str(",1");
        }
        out.push('\n');
    }
    out
}

/// RFC 4180 标准 CSV 离线解析导入（处理 UTF-8 BOM、引号内逗号与换行、双引号转义 `""`）。
pub fn import_csv(csv_text: &str) -> Result<Vec<Contact>, ProjectError> {
    let stripped = csv_text.strip_prefix('\u{feff}').unwrap_or(csv_text);
    let rows = parse_csv_rows(stripped)?;
    if rows.is_empty() {
        return Err(ProjectError::InvalidMetadata);
    }

    let header: Vec<String> = rows[0]
        .iter()
        .map(|h| h.trim().to_ascii_lowercase())
        .collect();
    let name_idx = header
        .iter()
        .position(|h| h == "name")
        .ok_or(ProjectError::InvalidMetadata)?;

    let find_col = |key: &str| header.iter().position(|h| h == key);
    let id_idx = find_col("id");
    let org_idx = find_col("org");
    let title_idx = find_col("title");
    let phone_idx = find_col("phone");
    let email_idx = find_col("email");
    let wechat_idx = find_col("wechat");
    let group_idx = find_col("group");
    let tags_idx = find_col("tags");
    let roles_idx = find_col("roles");
    let custom_idx = find_col("custom_fields");

    let mut contacts = Vec::new();
    // 只有带织档版本标记的表格才去掉保护前缀。第三方文件中的单引号按原文处理。
    let escaped = find_col("folderweave_escaped_v1");
    for mut row in rows.into_iter().skip(1) {
        if escaped.and_then(|i| row.get(i)).is_some_and(|v| v == "1") {
            for field in &mut row {
                if field.starts_with('\'') {
                    field.remove(0);
                }
            }
        }
        if row.iter().all(|cell| cell.trim().is_empty()) {
            continue;
        }
        let get_opt = |idx: Option<usize>| -> Option<String> {
            idx.and_then(|i| row.get(i))
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
        };
        let raw_name = row
            .get(name_idx)
            .map(String::as_str)
            .ok_or(ProjectError::InvalidMetadata)?;
        let name = validate_contact_name(raw_name)?;
        let id = get_opt(id_idx).unwrap_or_else(|| Uuid::new_v4().to_string());
        let tags = tags_idx
            .and_then(|i| row.get(i))
            .map(|s| split_escaped_list(s))
            .unwrap_or_default();
        let roles = roles_idx
            .and_then(|i| row.get(i))
            .map(|s| split_escaped_list(s))
            .unwrap_or_default();
        let custom_fields = custom_idx
            .and_then(|i| row.get(i))
            .map(|s| parse_custom_fields(s))
            .unwrap_or_default();

        contacts.push(Contact {
            id,
            name,
            org: get_opt(org_idx),
            title: get_opt(title_idx),
            phone: get_opt(phone_idx),
            email: get_opt(email_idx),
            wechat: get_opt(wechat_idx),
            group: get_opt(group_idx),
            tags,
            custom_fields,
            roles,
            linked_project_ids: Vec::new(),
            linked_record_ids: Vec::new(),
            workspace_id: None,
        });
    }
    Ok(contacts)
}

fn csv_escape_field(field: &str) -> String {
    if field.contains([',', '"', '\n', '\r']) {
        let mut out = String::with_capacity(field.len() + 2);
        out.push('"');
        for ch in field.chars() {
            if ch == '"' {
                out.push_str("\"\"");
            } else {
                out.push(ch);
            }
        }
        out.push('"');
        out
    } else {
        field.to_owned()
    }
}

fn parse_csv_rows(input: &str) -> Result<Vec<Vec<String>>, ProjectError> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut current_row: Vec<String> = Vec::new();
    let mut current_field = String::new();
    let mut in_quotes = false;
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    current_field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                current_field.push(ch);
            }
        } else {
            match ch {
                '"' if current_field.is_empty() => {
                    in_quotes = true;
                }
                ',' => {
                    current_row.push(std::mem::take(&mut current_field));
                }
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    current_row.push(std::mem::take(&mut current_field));
                    rows.push(std::mem::take(&mut current_row));
                }
                '\n' => {
                    current_row.push(std::mem::take(&mut current_field));
                    rows.push(std::mem::take(&mut current_row));
                }
                other => {
                    current_field.push(other);
                }
            }
        }
    }

    if in_quotes {
        return Err(ProjectError::InvalidMetadata);
    }
    if !current_field.is_empty() || !current_row.is_empty() {
        current_row.push(current_field);
        rows.push(current_row);
    }
    Ok(rows)
}

fn join_escaped_list(items: &[String]) -> String {
    items
        .iter()
        .map(|s| s.replace('\\', "\\\\").replace(';', "\\;"))
        .collect::<Vec<_>>()
        .join(";")
}

fn split_escaped_list(raw: &str) -> Vec<String> {
    if raw.trim().is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if let Some(next) = chars.next() {
                cur.push(next);
            }
        } else if ch == ';' {
            let trimmed = cur.trim();
            if !trimmed.is_empty() {
                out.push(trimmed.to_owned());
            }
            cur.clear();
        } else {
            cur.push(ch);
        }
    }
    let trimmed = cur.trim();
    if !trimmed.is_empty() {
        out.push(trimmed.to_owned());
    }
    out
}

fn serialize_custom_fields(fields: &BTreeMap<String, String>) -> String {
    fields
        .iter()
        .map(|(k, v)| {
            format!(
                "{}={}",
                k.replace('\\', "\\\\")
                    .replace(';', "\\;")
                    .replace('=', "\\="),
                v.replace('\\', "\\\\")
                    .replace(';', "\\;")
                    .replace('=', "\\=")
            )
        })
        .collect::<Vec<_>>()
        .join(";")
}

fn parse_custom_fields(raw: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    if raw.trim().is_empty() {
        return map;
    }
    let mut pairs = Vec::new();
    let mut cur = String::new();
    let mut escaped = false;
    for ch in raw.chars() {
        if escaped {
            cur.push('\\');
            cur.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == ';' {
            pairs.push(std::mem::take(&mut cur));
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        pairs.push(cur);
    }

    for pair in pairs {
        let mut key = String::new();
        let mut val = String::new();
        let mut in_val = false;
        let mut chars = pair.chars();
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                if let Some(next) = chars.next() {
                    if in_val {
                        val.push(next);
                    } else {
                        key.push(next);
                    }
                }
            } else if ch == '=' && !in_val {
                in_val = true;
            } else if in_val {
                val.push(ch);
            } else {
                key.push(ch);
            }
        }
        let k = key.trim();
        if !k.is_empty() {
            map.insert(k.to_owned(), val.trim().to_owned());
        }
    }
    map
}

/// 标准 vCard 3.0 (`.vcf`) 离线导出（支持中文 UTF-8 与自定义字段）。
pub fn export_vcard(contacts: &[Contact]) -> String {
    let mut lines = Vec::new();
    for c in contacts {
        lines.push("BEGIN:VCARD".to_owned());
        lines.push("VERSION:3.0".to_owned());
        lines.push(format!("UID:{}", escape_vcard(&c.id)));
        lines.push(format!("FN:{}", escape_vcard(&c.name)));
        lines.push(format!("N:{};;;;", escape_vcard(&c.name)));
        if let Some(org) = &c.org {
            lines.push(format!("ORG:{}", escape_vcard(org)));
        }
        if let Some(title) = &c.title {
            lines.push(format!("TITLE:{}", escape_vcard(title)));
        }
        if let Some(phone) = &c.phone {
            lines.push(format!("TEL;TYPE=CELL:{}", escape_vcard(phone)));
        }
        if let Some(email) = &c.email {
            lines.push(format!("EMAIL;TYPE=WORK:{}", escape_vcard(email)));
        }
        if let Some(wechat) = &c.wechat {
            lines.push(format!("X-WECHAT:{}", escape_vcard(wechat)));
        }
        if let Some(group) = &c.group {
            lines.push(format!("X-GROUP:{}", escape_vcard(group)));
        }
        if !c.tags.is_empty() {
            let escaped: Vec<String> = c.tags.iter().map(|t| escape_vcard(t)).collect();
            lines.push(format!("CATEGORIES:{}", escaped.join(",")));
        }
        for role in &c.roles {
            lines.push(format!("ROLE:{}", escape_vcard(role)));
        }
        for (k, v) in &c.custom_fields {
            lines.push(format!(
                "X-FW-FIELD:{};{}",
                escape_vcard(k),
                escape_vcard(v)
            ));
        }
        lines.push("END:VCARD".to_owned());
    }
    let mut out = lines.join("\r\n");
    if !out.is_empty() {
        out.push_str("\r\n");
    }
    out
}

/// 标准 vCard (`.vcf`) 离线解析导入。
pub fn import_vcard(vcf_text: &str) -> Result<Vec<Contact>, ProjectError> {
    let lines = unfold_vcard_lines(vcf_text);
    let mut in_card = false;
    let mut contacts = Vec::new();
    let mut current: Option<Contact> = None;

    for line in lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let upper = trimmed.to_ascii_uppercase();
        if upper == "BEGIN:VCARD" {
            if in_card {
                return Err(ProjectError::InvalidMetadata);
            }
            in_card = true;
            current = Some(Contact {
                id: Uuid::new_v4().to_string(),
                name: String::new(),
                org: None,
                title: None,
                phone: None,
                email: None,
                wechat: None,
                group: None,
                tags: Vec::new(),
                custom_fields: BTreeMap::new(),
                roles: Vec::new(),
                linked_project_ids: Vec::new(),
                linked_record_ids: Vec::new(),
                workspace_id: None,
            });
            continue;
        }
        if upper == "END:VCARD" {
            if !in_card {
                return Err(ProjectError::InvalidMetadata);
            }
            let card = current.take().ok_or(ProjectError::InvalidMetadata)?;
            card.validate()?;
            contacts.push(card);
            in_card = false;
            continue;
        }
        if !in_card {
            continue;
        }
        let Some(card) = current.as_mut() else {
            continue;
        };
        let Some((raw_key, raw_value)) = trimmed.split_once(':') else {
            continue;
        };
        let prop_name = raw_key
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_uppercase();
        match prop_name.as_str() {
            "UID" => {
                let v = unescape_vcard(raw_value.trim());
                if !v.is_empty() {
                    card.id = v;
                }
            }
            "FN" => {
                card.name = unescape_vcard(raw_value.trim());
            }
            "N" if card.name.is_empty() => {
                let parts: Vec<String> = raw_value
                    .split(';')
                    .map(|p| unescape_vcard(p.trim()))
                    .filter(|p| !p.is_empty())
                    .collect();
                if !parts.is_empty() {
                    card.name = parts.join(" ");
                }
            }
            "ORG" => {
                let v = unescape_vcard(raw_value.trim());
                if !v.is_empty() {
                    card.org = Some(v);
                }
            }
            "TITLE" => {
                let v = unescape_vcard(raw_value.trim());
                if !v.is_empty() {
                    card.title = Some(v);
                }
            }
            "TEL" => {
                let v = unescape_vcard(raw_value.trim());
                if !v.is_empty() {
                    card.phone = Some(v);
                }
            }
            "EMAIL" => {
                let v = unescape_vcard(raw_value.trim());
                if !v.is_empty() {
                    card.email = Some(v);
                }
            }
            "X-WECHAT" => {
                let v = unescape_vcard(raw_value.trim());
                if !v.is_empty() {
                    card.wechat = Some(v);
                }
            }
            "X-GROUP" => {
                let v = unescape_vcard(raw_value.trim());
                if !v.is_empty() {
                    card.group = Some(v);
                }
            }
            "CATEGORIES" => {
                for tag in split_vcard_escaped(raw_value, ',') {
                    if !tag.is_empty() && !card.tags.contains(&tag) {
                        card.tags.push(tag);
                    }
                }
            }
            "ROLE" => {
                let v = unescape_vcard(raw_value.trim());
                if !v.is_empty() && !card.roles.contains(&v) {
                    card.roles.push(v);
                }
            }
            "X-FW-FIELD" => {
                let parts = split_vcard_escaped(raw_value, ';');
                if parts.len() >= 2 && !parts[0].is_empty() {
                    card.custom_fields
                        .insert(parts[0].clone(), parts[1..].join(";"));
                }
            }
            _ => {}
        }
    }

    if in_card || contacts.is_empty() {
        return Err(ProjectError::InvalidMetadata);
    }
    Ok(contacts)
}

fn unfold_vcard_lines(input: &str) -> Vec<String> {
    let normalized = input.replace("\r\n", "\n");
    let mut out: Vec<String> = Vec::new();
    for raw in normalized.split('\n') {
        if (raw.starts_with(' ') || raw.starts_with('\t')) && !out.is_empty() {
            if let Some(last) = out.last_mut() {
                last.push_str(&raw[1..]);
            }
        } else {
            out.push(raw.to_owned());
        }
    }
    out
}

fn escape_vcard(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            ',' => out.push_str("\\,"),
            ';' => out.push_str("\\;"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            _ => out.push(ch),
        }
    }
    out
}

fn unescape_vcard(input: &str) -> String {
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

fn split_vcard_escaped(input: &str, sep: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = input.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') | Some('N') => cur.push('\n'),
                Some(next) => cur.push(next),
                None => cur.push('\\'),
            }
        } else if ch == sep {
            out.push(cur.trim().to_owned());
            cur.clear();
        } else {
            cur.push(ch);
        }
    }
    out.push(cur.trim().to_owned());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_contact() -> Contact {
        let mut c = Contact::new("张工").unwrap();
        c.id = "c-001".to_owned();
        c.org = Some("华东设计院, 结构一所".to_owned());
        c.title = Some("高级工程师 \"主审\"".to_owned());
        c.phone = Some("138-0000-1234".to_owned());
        c.email = Some("zhang@example.local".to_owned());
        c.wechat = Some("zhang_struct".to_owned());
        c.group = Some("审图团队".to_owned());
        c.tags = vec!["结构".to_owned(), "施工图".to_owned()];
        c.roles = vec!["复审人".to_owned(), "结构负责人".to_owned()];
        c.custom_fields
            .insert("执业证号".to_owned(), "S2026-001".to_owned());
        c.custom_fields
            .insert("备注".to_owned(), "仅限周二;周四评审".to_owned());
        c
    }

    #[test]
    fn spreadsheet_escape_is_exactly_reversible_only_for_our_own_rows() {
        let mut c = Contact::new("@名字").unwrap();
        c.phone = Some("+86 13800000000".into());
        c.title = Some("'@原文".into());
        c.org = Some("''+前缀".into());
        c.tags = vec!["=公式".into(), "@标签".into()];
        let raw = export_spreadsheet_csv(std::slice::from_ref(&c));
        assert!(raw.contains("'@名字") && raw.contains("'+86"));
        assert_eq!(import_csv(&raw).unwrap(), vec![c]);
        let third = import_csv("name,phone,title\n'@人,'+86,'=原文").unwrap();
        assert_eq!(third[0].name, "'@人");
        assert_eq!(third[0].phone.as_deref(), Some("'+86"));
        assert_eq!(third[0].title.as_deref(), Some("'=原文"));
    }

    #[test]
    fn csv_roundtrip_handles_chinese_quotes_and_commas() {
        let original = vec![sample_contact()];
        let csv = export_csv(&original);
        assert!(csv.contains("\"华东设计院, 结构一所\""));
        assert!(csv.contains("\"高级工程师 \"\"主审\"\"\""));

        let parsed = import_csv(&csv).unwrap();
        assert_eq!(parsed, original);

        // 带 UTF-8 BOM 与引号内多行字段的 CSV 正常解析
        let bom_csv = format!("\u{feff}{csv}");
        assert_eq!(import_csv(&bom_csv).unwrap(), original);
    }

    #[test]
    fn vcard_roundtrip_handles_chinese_and_custom_fields() {
        let original = vec![sample_contact()];
        let vcf = export_vcard(&original);
        assert!(vcf.contains("BEGIN:VCARD"));
        assert!(vcf.contains("FN:张工"));
        assert!(vcf.contains("X-WECHAT:zhang_struct"));

        let parsed = import_vcard(&vcf).unwrap();
        assert_eq!(parsed, original);

        assert_eq!(import_vcard("invalid"), Err(ProjectError::InvalidMetadata));
    }

    #[test]
    fn workspace_isolation_and_redacted_export_do_not_leak_contact_info() {
        let mut book = ContactBook::new();
        let mut c1 = sample_contact();
        c1.workspace_id = Some("ws-a".to_owned());
        let mut c2 = Contact::new("李工").unwrap();
        c2.id = "c-002".to_owned();
        c2.phone = Some("139-9999-8888".to_owned());
        c2.workspace_id = Some("ws-b".to_owned());

        book.add(c1).unwrap();
        book.add(c2).unwrap();

        // 切空间查询严格隔离
        assert_eq!(book.list_for_workspace("ws-a").len(), 1);
        assert_eq!(book.list_for_workspace("ws-b").len(), 1);
        assert!(book.search("ws-a", "李工").is_empty());

        // 跨空间指派被拒绝
        assert_eq!(
            book.assign_local("ws-a", "c-002", "proj-1", "审图人"),
            Err(ProjectError::InvalidMetadata)
        );
        let assigned = book
            .assign_local("ws-a", "c-001", "proj-1", "审图人")
            .unwrap();
        assert_eq!(assigned.display_name, "张工");

        // 脱敏导出不包含电话/邮箱/微信
        let redacted = book.export_redacted_for_workspace("ws-a");
        let serialized = serde_json::to_string(&redacted).unwrap();
        assert!(!serialized.contains("138-0000-1234"));
        assert!(!serialized.contains("zhang@example.local"));
        assert!(!serialized.contains("zhang_struct"));
        assert!(serialized.contains("张工"));
    }
}
