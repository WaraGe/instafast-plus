//! Shared UI state context passed across the GTK4 shell, rail, drawers, and modals.

use crate::core::config::{AppConfig, Language};
use crate::core::i18n;
use crate::core::paths::AppPaths;
use crate::ipc::{HudCounters, UiAction};
use crate::vault::VaultService;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

#[derive(Clone)]
pub struct UiContext {
    pub paths: AppPaths,
    pub config: Rc<RefCell<AppConfig>>,
    pub vault: VaultService,
    pub counters: Rc<RefCell<HudCounters>>,
    pub action_tx: async_channel::Sender<UiAction>,
    pub tokio_rt: Arc<tokio::runtime::Runtime>,
    pub is_demo: bool,
    pub safe_mode: bool,
}

impl UiContext {
    pub fn lang(&self) -> Language {
        self.config.borrow().language
    }

    pub fn t(&self, key: &str) -> &'static str {
        i18n::t(self.lang(), key)
    }

    pub fn active_account_id(&self) -> String {
        self.config.borrow().active_account_id.clone()
    }

    pub fn emit(&self, action: UiAction) {
        let _ = self.action_tx.try_send(action);
    }
}
