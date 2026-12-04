//! Multi-account profile manager for InstaFast Plus.
//!
//! Creates, switches, and removes isolated Instagram account profiles. Each
//! account owns:
//! - Isolated WebKit `NetworkSession` data directory (`state/accounts/<id>/webkit-data`)
//! - Isolated WebKit cache directory (`cache/accounts/<id>/webkit-cache`)
//! - Dedicated SQLCipher Vault namespace (`AppPaths::account_vault_namespace(id)`)

use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

use chrono::Utc;

use crate::core::config::{
    AccountProfile, AppConfig, ConfigError, ConfigStore, ProxyConfig, validate_and_clamp,
};
use crate::core::paths::AppPaths;

/// Instagram-inspired accent color rotation assigned to new account profiles.
const ACCOUNT_AVATAR_COLORS: &[&str] = &[
    "#E1306C", "#833AB4", "#F77737", "#405DE6", "#C13584", "#FCAF45",
];

/// Resolved filesystem & vault isolation bundle for a single account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountIsolation {
    pub account_id: String,
    pub webkit_data_dir: PathBuf,
    pub webkit_cache_dir: PathBuf,
    pub cookies_path: PathBuf,
    pub vault_namespace: String,
}

/// High-level account manager binding [`AppPaths`] and [`ConfigStore`].
#[derive(Debug, Clone)]
pub struct AccountManager {
    paths: AppPaths,
    store: ConfigStore,
}

impl AccountManager {
    pub fn new(paths: AppPaths) -> Self {
        let store = ConfigStore::from_paths(&paths);
        Self { paths, store }
    }

    pub fn paths(&self) -> &AppPaths {
        &self.paths
    }

    /// Returns the isolation paths and Vault namespace for `account_id`.
    pub fn isolation_for(&self, account_id: &str) -> AccountIsolation {
        let safe = AppPaths::sanitize_account_id(account_id);
        AccountIsolation {
            webkit_data_dir: self.paths.account_session_dir(&safe),
            webkit_cache_dir: self.paths.account_cache_dir(&safe),
            cookies_path: self.paths.account_cookies_path(&safe),
            vault_namespace: self.paths.account_vault_namespace(&safe),
            account_id: safe,
        }
    }

    /// Creates a new isolated account profile, initializes its `0o700` WebKit
    /// data/cache directories, and persists `config`.
    pub fn create_account(
        &self,
        config: &mut AppConfig,
        display_name: impl Into<String>,
        username_hint: impl Into<String>,
        proxy: ProxyConfig,
    ) -> Result<(AccountProfile, AccountIsolation), ConfigError> {
        let mut profile = add_account(config, display_name, proxy)?;
        let hint = username_hint.into().trim().trim_start_matches('@').to_owned();
        if !hint.is_empty() {
            profile.username_hint = hint.clone();
            if let Some(entry) = config.accounts.iter_mut().find(|a| a.id == profile.id) {
                entry.username_hint = hint;
            }
        }
        self.paths.ensure_account(&profile.id)?;
        self.store.save(config)?;
        let isolation = self.isolation_for(&profile.id);
        Ok((profile, isolation))
    }

    /// Switches the active account, ensures its isolated directories exist,
    /// and persists `config`.
    pub fn switch_account(
        &self,
        config: &mut AppConfig,
        account_id: &str,
    ) -> Result<AccountIsolation, ConfigError> {
        switch_account(config, account_id)?;
        self.paths.ensure_account(account_id)?;
        self.store.save(config)?;
        Ok(self.isolation_for(account_id))
    }

    /// Removes an account profile (never removing the last remaining account),
    /// optionally deletes its local WebKit data & cache directories, and saves `config`.
    pub fn remove_account(
        &self,
        config: &mut AppConfig,
        account_id: &str,
        wipe_local_data: bool,
    ) -> Result<AccountProfile, ConfigError> {
        let removed = remove_account(config, account_id)?;
        self.store.save(config)?;
        if wipe_local_data {
            let state_root = self.paths.account_state_root(&removed.id);
            if state_root.exists() {
                let _ = fs::remove_dir_all(&state_root);
            }
            let cache_root = self.paths.account_cache_root(&removed.id);
            if cache_root.exists() {
                let _ = fs::remove_dir_all(&cache_root);
            }
        }
        Ok(removed)
    }

    /// Lists all configured account profiles alongside their isolation metadata.
    pub fn list_accounts<'a>(
        &self,
        config: &'a AppConfig,
    ) -> Vec<(&'a AccountProfile, AccountIsolation)> {
        config
            .accounts
            .iter()
            .map(|profile| (profile, self.isolation_for(&profile.id)))
            .collect()
    }
}

/// Returns the active account profile from `config`, falling back to the first profile.
pub fn active_account(config: &AppConfig) -> Option<&AccountProfile> {
    config.active_account()
}

/// Mutable reference to the active account profile.
pub fn active_account_mut(config: &mut AppConfig) -> Option<&mut AccountProfile> {
    let idx = config
        .accounts
        .iter()
        .position(|a| a.id == config.active_account_id)
        .or_else(|| (!config.accounts.is_empty()).then_some(0))?;
    config.accounts.get_mut(idx)
}

/// Appends a new isolated account profile to `config` with a unique safe ID.
pub fn add_account(
    config: &mut AppConfig,
    display_name: impl Into<String>,
    proxy: ProxyConfig,
) -> Result<AccountProfile, ConfigError> {
    let name = display_name.into().trim().to_owned();
    if name.is_empty() {
        return Err(ConfigError::EmptyDisplayName);
    }

    let existing: HashSet<&str> = config.accounts.iter().map(|a| a.id.as_str()).collect();
    let mut seq = config.accounts.len() + 1;
    let id = loop {
        let candidate = format!("acc-{seq}");
        if !existing.contains(candidate.as_str()) {
            break candidate;
        }
        seq += 1;
    };

    let color = ACCOUNT_AVATAR_COLORS[config.accounts.len() % ACCOUNT_AVATAR_COLORS.len()];
    let profile = AccountProfile {
        id,
        display_name: name,
        username_hint: String::new(),
        avatar_color: color.to_owned(),
        proxy,
        user_agent_override: None,
        mobile_device_id: None,
        mobile_android_id: None,
        created_at: Utc::now().timestamp(),
    };
    config.accounts.push(profile.clone());
    validate_and_clamp(config);
    Ok(profile)
}

/// Removes an account profile by `account_id`, always preserving at least one account.
pub fn remove_account(
    config: &mut AppConfig,
    account_id: &str,
) -> Result<AccountProfile, ConfigError> {
    if config.accounts.len() <= 1 {
        return Err(ConfigError::CannotRemoveLastAccount);
    }
    let Some(pos) = config.accounts.iter().position(|a| a.id == account_id) else {
        return Err(ConfigError::AccountNotFound(account_id.to_owned()));
    };
    let removed = config.accounts.remove(pos);
    if config.active_account_id == removed.id
        && let Some(first) = config.accounts.first()
    {
        config.active_account_id = first.id.clone();
    }
    validate_and_clamp(config);
    Ok(removed)
}

/// Switches the active account ID if `account_id` exists in `config.accounts`.
pub fn switch_account(config: &mut AppConfig, account_id: &str) -> Result<(), ConfigError> {
    if !config.accounts.iter().any(|a| a.id == account_id) {
        return Err(ConfigError::AccountNotFound(account_id.to_owned()));
    }
    config.active_account_id = account_id.to_owned();
    Ok(())
}
