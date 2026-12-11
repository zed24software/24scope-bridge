use std::time::Duration;

use anyhow::Result;
use tokio::sync::mpsc::UnboundedSender;

use crate::{
    channels, paths,
    state::{AppState, VoiceStatus},
    updates::{CURRENT_VERSION, RELEASES_URL},
};

#[cfg(not(target_os = "linux"))]
mod desktop;
#[cfg(not(target_os = "linux"))]
pub use desktop::run;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::run;

const REFRESH_INTERVAL: Duration = Duration::from_millis(500);

pub enum TrayCommand {
    ToggleActivity,
    Reauthenticate,
    CheckForUpdates,
}

#[derive(Clone, Copy)]
enum Action {
    ToggleActivity,
    Reauthenticate,
    OpenDataDir,
    Updates,
    Exit,
}

#[derive(Clone, PartialEq)]
struct View {
    discord: String,
    voice: String,
    channel: String,
    callsign: String,
    activity: bool,
    updates: String,
    update_available: bool,
}

impl View {
    fn from_state(state: &AppState) -> Self {
        let discord = {
            let slot = state.activity.read().unwrap();
            match slot.as_ref() {
                None => "Discord: Disconnected".to_string(),
                Some(session) if !session.has_token => {
                    "Discord: Connected (not signed in)".to_string()
                }
                Some(session) => match &session.user {
                    Some(user) => format!(
                        "Discord: Signed in as {}",
                        user.global_name.as_deref().unwrap_or(&user.username)
                    ),
                    None => "Discord: Signed in".to_string(),
                },
            }
        };

        let bridge = state.bridge.read().unwrap();
        let voice = match bridge.voice_status {
            VoiceStatus::Unconfigured => "Voice: Not configured",
            VoiceStatus::Connecting => "Voice: Connecting...",
            VoiceStatus::Connected => "Voice: Connected",
            VoiceStatus::Failed => "Voice: Sign-in failed",
        };

        let selected = &bridge.selected_channel;
        let channel = match selected["id"].as_str().and_then(channels::by_id) {
            Some(entry) => format!("{} ({})", entry.position, entry.frequency),
            None => selected["name"].as_str().unwrap_or("None").to_string(),
        };

        let (updates, update_available) = match &bridge.latest_release {
            Some(tag) => (format!("Download update ({tag})"), true),
            None => (format!("Check for updates (v{CURRENT_VERSION})"), false),
        };

        Self {
            discord,
            voice: voice.to_string(),
            channel: format!("Channel: {channel}"),
            callsign: format!("Callsign: {}", bridge.callsign().unwrap_or("—")),
            activity: bridge.activity_enabled,
            updates,
            update_available,
        }
    }

    fn activity_label(&self) -> &'static str {
        if self.activity {
            "Activity: On"
        } else {
            "Activity: Off"
        }
    }
}

fn load_rgba_icon() -> Result<(Vec<u8>, u32, u32)> {
    let image = image::load_from_memory(include_bytes!("../../assets/icon.png"))?.into_rgba8();
    let (width, height) = image.dimensions();
    Ok((image.into_raw(), width, height))
}

fn open_data_dir() {
    let dir = match paths::app_data_dir() {
        Ok(dir) => dir,
        Err(err) => {
            eprintln!("[tray] {err:#}");
            return;
        }
    };
    if let Err(err) = std::fs::create_dir_all(&dir).and_then(|_| open::that_detached(&dir)) {
        eprintln!("[tray] could not open {}: {err}", dir.display());
    }
}

fn perform(action: Action, view: Option<&View>, commands: &UnboundedSender<TrayCommand>) {
    let command = match action {
        Action::ToggleActivity => TrayCommand::ToggleActivity,
        Action::Reauthenticate => TrayCommand::Reauthenticate,
        Action::OpenDataDir => {
            open_data_dir();
            return;
        }
        Action::Updates if view.is_some_and(|v| v.update_available) => {
            if let Err(err) = open::that_detached(RELEASES_URL) {
                eprintln!("[tray] could not open releases page: {err}");
            }
            return;
        }
        Action::Updates => TrayCommand::CheckForUpdates,
        Action::Exit => std::process::exit(0),
    };
    let _ = commands.send(command);
}
