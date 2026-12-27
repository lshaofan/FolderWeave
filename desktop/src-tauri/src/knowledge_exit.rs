//! 退出意图仅在所有相关编辑器确认已写入后放行一次。关闭某个副窗不打断其他窗口。
use super::{
    authorized, require_v1, AppHandle, Desktop, DesktopResult, Manager, WebviewWindow,
    WorkspaceError,
};
use std::sync::{mpsc, Mutex};
use std::time::Duration;

use std::collections::BTreeSet;
use uuid::Uuid;
type Windows = BTreeSet<String>;
#[derive(Clone, Debug, PartialEq, Eq)]
enum Intent {
    Close(String),
    Quit,
    Restart,
}
enum Request {
    Pass,
    Hold,
    Send(Uuid, Windows),
}
#[derive(Debug, PartialEq, Eq)]
enum Response {
    Stale,
    Wait,
    Stop(Windows),
    Ready(Intent),
}
struct Attempt {
    intent: Intent,
    token: Uuid,
    participants: Windows,
    missing: Windows,
    watchdog: Option<mpsc::Sender<()>>,
}

#[derive(Default)]
pub(super) struct Gate {
    editors: Windows,
    attempt: Option<Attempt>,
}
impl Gate {
    fn register(&mut self, label: &str, active: bool) -> Windows {
        let changed = if active {
            self.editors.insert(label.into())
        } else {
            self.editors.remove(label)
        };
        if changed
            && self
                .attempt
                .as_ref()
                .is_some_and(|a| !matches!(&a.intent,Intent::Close(window) if window!=label))
        {
            return self.cancel(None);
        }
        Windows::new()
    }
    fn request(&mut self, intent: Intent) -> Request {
        if let Some(a) = &self.attempt {
            if a.intent == intent && a.missing.is_empty() {
                self.attempt = None;
                return Request::Pass;
            }
            return Request::Hold;
        }
        let participants: Windows = match &intent {
            Intent::Close(window) => self.editors.get(window).cloned().into_iter().collect(),
            _ => self.editors.clone(),
        };
        if participants.is_empty() {
            return Request::Pass;
        }
        let token = Uuid::new_v4();
        self.attempt = Some(Attempt {
            intent,
            token,
            participants: participants.clone(),
            missing: participants.clone(),
            watchdog: None,
        });
        Request::Send(token, participants)
    }
    fn answer(&mut self, token: Uuid, label: &str, ok: bool) -> Response {
        let Some(a) = self
            .attempt
            .as_mut()
            .filter(|a| a.token == token && a.participants.contains(label))
        else {
            return Response::Stale;
        };
        if !ok {
            return Response::Stop(self.cancel(Some(token)));
        }
        if !a.missing.remove(label) {
            return Response::Stale;
        }
        if a.missing.is_empty() {
            Response::Ready(a.intent.clone())
        } else {
            Response::Wait
        }
    }
    fn cancel(&mut self, token: Option<Uuid>) -> Windows {
        if token.is_some_and(|t| self.attempt.as_ref().is_none_or(|a| a.token != t)) {
            return Windows::new();
        }
        self.attempt
            .take()
            .map(|a| a.participants)
            .unwrap_or_default()
    }
}

fn locked<T>(app: &AppHandle, action: impl FnOnce(&mut Gate) -> T) -> DesktopResult<T> {
    let gate = app.state::<Mutex<Gate>>();
    let mut gate = gate.lock().map_err(|_| WorkspaceError::StorageError)?;
    Ok(action(&mut gate))
}

fn resume(app: &AppHandle, windows: Windows) {
    for label in windows {
        if let Some(view) = app.get_webview_window(&label) {
            let _ = view.eval("window.dispatchEvent(new Event('folderweave-knowledge-resume'))");
        }
    }
}

fn cancel(app: &AppHandle, token: Option<Uuid>) {
    if let Ok(windows) = locked(app, |gate| gate.cancel(token)) {
        resume(app, windows);
    }
}

pub(super) fn blocked(app: &AppHandle) {
    cancel(app, None);
}

pub(super) fn unregister(app: &AppHandle, label: &str) {
    if let Ok(windows) = locked(app, |gate| gate.register(label, false)) {
        resume(app, windows);
    }
}

// 原生关闭回调不可等待异步写盘。先阻止关闭，收到全部回执后再走原有检查并消费一次许可。
fn ready(app: &AppHandle, intent: Intent) -> bool {
    let quit = !matches!(intent, Intent::Close(_));
    let (stop, rx) = mpsc::channel();
    let request = locked(app, |gate| {
        let request = gate.request(intent);
        if let (Request::Send(..), Some(a)) = (&request, &mut gate.attempt) {
            a.watchdog = Some(stop);
        }
        request
    });
    let (token, windows) = match request {
        Ok(Request::Pass) => return true,
        Ok(Request::Send(token, windows)) => (token, windows),
        _ => return false,
    };
    let script = format!(
        "window.dispatchEvent(new CustomEvent('folderweave-knowledge-flush',{{detail:{{token:'{token}',quit:{quit}}}}}))"
    );
    for label in windows {
        let dispatched = app
            .get_webview_window(&label)
            .is_some_and(|view| view.eval(&script).is_ok());
        if !dispatched {
            cancel(app, Some(token));
            return false;
        }
    }
    // 许可被消费或撤销后，发送端随 Attempt 释放，等待立即结束。超时只恢复编辑，绝不放行。
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if matches!(
            rx.recv_timeout(Duration::from_secs(30)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ) {
            cancel(&handle, Some(token));
        }
    });
    false
}

pub(super) fn close_allowed(app: &AppHandle, label: &str) -> bool {
    ready(app, Intent::Close(label.to_owned()))
}
pub(super) fn quit_allowed(app: &AppHandle) -> bool {
    ready(app, Intent::Quit)
}

// Tauri 的重启退出码不能通过 prevent_exit 中断，因此要在调用 restart 之前检查。
pub(super) fn restart(app: &AppHandle) -> DesktopResult<()> {
    let host = app.state::<Desktop>();
    if app
        .webview_windows()
        .keys()
        .any(|label| host.is_dirty(label) || host.has_active_tasks(label))
    {
        blocked(app);
        return Err(WorkspaceError::DraftPending.into());
    }
    if ready(app, Intent::Restart) {
        app.request_restart();
    }
    Ok(())
}

#[tauri::command]
pub fn hub_knowledge_editor(
    window: WebviewWindow,
    version: u32,
    active: bool,
) -> DesktopResult<()> {
    require_v1(version)?;
    authorized(&window)?;
    let app = window.app_handle();
    let release = locked(app, |gate| gate.register(window.label(), active))?;
    resume(app, release);
    Ok(())
}

#[tauri::command]
pub fn hub_knowledge_flushed(
    window: WebviewWindow,
    version: u32,
    token: Uuid,
    ok: bool,
) -> DesktopResult<()> {
    require_v1(version)?;
    authorized(&window)?;
    let app = window.app_handle();
    match locked(app, |gate| gate.answer(token, window.label(), ok))? {
        Response::Stale => return Err(WorkspaceError::StaleRevision.into()),
        Response::Wait => (),
        Response::Stop(windows) => {
            resume(app, windows);
            let _ = window.show();
            let _ = window.set_focus();
        }
        Response::Ready(Intent::Quit) => app.exit(0),
        Response::Ready(Intent::Restart) => restart(app)?,
        Response::Ready(Intent::Close(_)) => {
            window.close().map_err(|_| {
                cancel(app, Some(token));
                super::session::Error::Query {
                    code: "WINDOW_CLOSE_FAILED",
                }
            })?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn editors() -> Gate {
        let mut g = Gate::default();
        g.register("main", true);
        g.register("second", true);
        g
    }
    fn begin(g: &mut Gate, action: Intent, windows: &[&str]) -> Uuid {
        let Request::Send(token, participants) = g.request(action) else {
            panic!("未请求保存")
        };
        assert_eq!(
            participants,
            windows.iter().map(|s| s.to_string()).collect()
        );
        token
    }
    #[test]
    fn quit_requires_each_editor_once_and_the_final_permit_cannot_be_replayed() {
        let mut g = editors();
        let token = begin(&mut g, Intent::Quit, &["main", "second"]);
        assert_eq!(g.answer(token, "third", true), Response::Stale);
        assert_eq!(g.answer(token, "main", true), Response::Wait);
        assert_eq!(g.answer(token, "main", true), Response::Stale);
        assert!(matches!(g.request(Intent::Quit), Request::Hold));
        assert_eq!(
            g.answer(token, "second", true),
            Response::Ready(Intent::Quit)
        );
        assert!(matches!(g.request(Intent::Quit), Request::Pass));
        let again = begin(&mut g, Intent::Quit, &["main", "second"]);
        assert_ne!(again, token);
        assert_eq!(g.answer(token, "second", true), Response::Stale);
    }
    #[test]
    fn abort_timeout_or_late_input_releases_all_editors_without_authorizing_exit() {
        let mut g = editors();
        let labels = Windows::from(["main".into(), "second".into()]);
        let t = begin(&mut g, Intent::Quit, &["main", "second"]);
        assert_eq!(g.answer(t, "main", true), Response::Wait);
        assert_eq!(g.answer(t, "main", false), Response::Stop(labels.clone()));
        assert_eq!(g.answer(t, "second", true), Response::Stale);
        let again = begin(&mut g, Intent::Quit, &["main", "second"]);
        assert!(g.cancel(Some(t)).is_empty());
        assert_eq!(g.cancel(Some(again)), labels);
        assert_eq!(g.answer(again, "main", true), Response::Stale);
        let restart = begin(&mut g, Intent::Restart, &["main", "second"]);
        assert_eq!(
            g.answer(restart, "second", false),
            Response::Stop(labels.clone())
        );
        let last = begin(&mut g, Intent::Quit, &["main", "second"]);
        assert_eq!(g.register("third", true), labels);
        assert_eq!(g.answer(last, "main", true), Response::Stale);
    }
    #[test]
    fn close_checks_only_that_window_and_task_or_dirty_cancellation_revokes_approval() {
        let mut g = editors();
        let action = Intent::Close("second".into());
        let t = begin(&mut g, action.clone(), &["second"]);
        assert_eq!(g.answer(t, "main", true), Response::Stale);
        assert_eq!(g.answer(t, "second", true), Response::Ready(action.clone()));
        assert_eq!(g.cancel(None), Windows::from(["second".into()]));
        let t = begin(&mut g, action.clone(), &["second"]);
        assert_eq!(g.answer(t, "second", true), Response::Ready(action.clone()));
        assert!(matches!(g.request(action), Request::Pass));
        g.register("second", false);
        let t = begin(&mut g, Intent::Restart, &["main"]);
        assert_eq!(g.answer(t, "main", true), Response::Ready(Intent::Restart));
        assert!(matches!(g.request(Intent::Restart), Request::Pass));
        g.register("main", false);
        assert!(matches!(g.request(Intent::Quit), Request::Pass));
    }
}
