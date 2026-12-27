//! 原件操作只检查用户授权根及本次操作涉及的子目录。拒绝覆盖，不降级到普通 rename。
use super::*;

pub(super) fn check_name(name: &str) -> Result<()> {
    let normalized = name.trim_end_matches([' ', '.']).to_ascii_lowercase();
    if matches!(
        normalized.as_str(),
        ".git" | ".gitignore" | ".gitattributes" | ".gitmodules"
    ) || normalized.starts_with(".folderweave")
        || name.contains(':')
    {
        return Err(BrowseError::AccessDenied.into());
    }
    Ok(())
}

/// 不能只检查最外层根，工作树可能位于当前授权树的任意层级。
pub(super) fn check_path(root: &Path, target: &Path) -> Result<()> {
    let relative = target
        .strip_prefix(root)
        .map_err(|_| BrowseError::AccessDenied)?;
    Browser::require_non_repository(root)?;
    let mut current = root.to_owned();
    for part in relative.iter() {
        check_name(part.to_str().ok_or(BrowseError::AccessDenied)?)?;
        current.push(part);
        let meta = fs::symlink_metadata(&current).map_err(BrowseError::from)?;
        if meta.is_symlink() {
            return Err(BrowseError::LinkBlocked.into());
        }
        if meta.is_dir() {
            Browser::require_non_repository(&current)?;
        }
    }
    Ok(())
}
