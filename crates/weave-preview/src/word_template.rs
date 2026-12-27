//! DOCX 模板只在离线工作进程中解压、预检和替换。工作台只接收已生成的字节和字段概览。
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};

pub type PrivacyFilter = fn(&str, &[std::ops::Range<usize>]) -> bool;

pub const SIZE: usize = 8 * 1024 * 1024;
#[derive(Serialize, Deserialize)]
pub struct Binding {
    pub value: Option<String>,
    pub sensitive: bool,
}
#[derive(Serialize, Deserialize)]
pub struct Request {
    pub template_base64: String,
    pub fields: BTreeMap<String, Binding>,
    pub mappings: BTreeMap<String, String>,
}
#[derive(Serialize, Deserialize, Debug)]
pub struct Field {
    pub key: String,
    pub field: Option<String>,
    pub value: Option<String>,
    pub count: usize,
    pub status: String,
    pub sensitive: bool,
}
#[derive(Serialize, Deserialize, Debug)]
pub struct Rendered {
    pub fields: Vec<Field>,
    pub output: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Failure {
    Invalid,
    Unsafe,
    Limit,
    Mapping,
}
#[cfg(any(test, target_os = "macos"))]
mod package;
#[cfg(any(test, target_os = "macos"))]
mod privacy;
#[cfg(any(test, target_os = "macos"))]
mod text;
#[cfg(target_os = "macos")]
pub(crate) fn worker(bytes: &[u8], restricted: PrivacyFilter) -> io::Result<Vec<u8>> {
    let input = serde_json::from_slice(bytes)?;
    Ok(serde_json::to_vec(&package::generate(input, restricted))?)
}
#[cfg(target_os = "macos")]
pub fn isolated(
    input: &Request,
    active: impl Fn() -> bool,
    test: bool,
) -> io::Result<Result<Rendered, Failure>> {
    crate::office::sandbox::exchange("docxform", &serde_json::to_vec(input)?, active, test)
}
#[cfg(not(target_os = "macos"))]
pub fn isolated(
    _: &Request,
    _: impl Fn() -> bool,
    _: bool,
) -> io::Result<Result<Rendered, Failure>> {
    Err(io::ErrorKind::Unsupported.into())
}
#[cfg(test)]
mod tests;
