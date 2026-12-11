use std::{fs, path::PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::paths;

#[derive(Serialize, Deserialize, Clone)]
pub struct VoiceCredentials {
    pub client_id: String,
    pub client_secret: String,
}

fn creds_file() -> Result<PathBuf> {
    Ok(paths::app_data_dir()?.join("voice-creds.json"))
}

pub fn read() -> Option<VoiceCredentials> {
    let text = fs::read_to_string(creds_file().ok()?).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn write(creds: &VoiceCredentials) -> Result<()> {
    fs::create_dir_all(paths::app_data_dir()?)?;
    fs::write(creds_file()?, serde_json::to_string(creds)?)?;
    Ok(())
}

pub fn clear() {
    if let Ok(file) = creds_file() {
        let _ = fs::remove_file(file);
    }
}
