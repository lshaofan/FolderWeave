//! A15 隔离解析验证。尚未向桌面宿主或离线组件开放。
#[cfg(all(test, target_os = "macos"))]
mod isolation;

#[cfg(test)]
fn require_isolation() -> std::io::Result<()> {
    if cfg!(target_os = "macos") && std::path::Path::new("/usr/bin/sandbox-exec").is_file() {
        Ok(())
    } else {
        Err(std::io::ErrorKind::Unsupported.into())
    }
}

#[cfg(all(test, not(target_os = "macos")))]
#[test]
fn no_unrestricted_fallback() {
    assert_eq!(
        require_isolation().unwrap_err().kind(),
        std::io::ErrorKind::Unsupported
    );
}
