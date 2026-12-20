use super::*;
use weave_app::smart::{Edit, View};

impl Desktop {
    pub fn smart_current(&self, session: &str) -> Result<View> {
        Ok(self.active(session)?.store()?.smart_current(session)?)
    }

    pub fn smart_apply(&self, session: &str, edit: Edit) -> Result<View> {
        let mut inner = self.active(session)?;
        let saved = inner.store()?.smart_apply(session, edit)?;
        for window in inner.windows.values_mut() {
            window.invalidate_graph_searches();
        }
        let wake: Vec<_> = inner
            .windows
            .values()
            .filter_map(|w| w.graph_active.as_ref().map(|g| g.signal.clone()))
            .collect();
        drop(inner);
        for signal in wake {
            signal()
        }
        Ok(saved)
    }
}
