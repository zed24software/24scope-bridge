use std::{fs, path::PathBuf};

use anyhow::{Context, Result};

pub fn app_data_dir() -> Result<PathBuf> {
    let base = dirs::config_dir().context("no config directory on this system")?;
    Ok(base.join("24scope-bridge"))
}

pub fn legacy_app_data_dir() -> Result<PathBuf> {
    let base = dirs::config_dir().context("no config directory on this system")?;
    Ok(base.join("pilot-client-bridge"))
}

pub fn rename_legacy_dir() -> Result<()> {
    let legacy_dir = legacy_app_data_dir()?;
    let new_dir = app_data_dir()?;
    if new_dir.exists() || !legacy_dir.exists() {
        return Ok(());
    }
    fs::rename(&legacy_dir, &new_dir).context("failed to rename legacy dir")
}