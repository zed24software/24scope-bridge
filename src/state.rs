use std::{
    collections::HashSet,
    sync::{Arc, Mutex, RwLock},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

use serde::Deserialize;
use serde_json::{Value, json};
use tokio::task::JoinHandle;

use crate::{
    auth::User,
    config::RpcConfig,
    rpc::{Command, RpcClient},
};

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum FlightPhase {
    Climb,
    Cruise,
    Descent,
    Approach,
    Ground,
}

#[derive(Default)]
pub struct FlightState {
    pub altitude: Option<f64>,
    pub heading: Option<f64>,
    pub groundspeed: Option<f64>,
    pub phase: Option<FlightPhase>,
    pub callsign: Option<String>,
    pub aircraft: Option<String>,
    pub departure: Option<String>,
    pub destination: Option<String>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum ControllerKind {
    Ground,
    Area,
}

pub struct ControllerState {
    pub station: String,
    pub kind: ControllerKind,
    pub aircraft_count: u32,
    pub started_at_ms: u64,
}

#[derive(Clone, Copy, PartialEq)]
pub enum VoiceStatus {
    Unconfigured,
    Connecting,
    Connected,
    Failed,
}

pub struct Bridge {
    pub flight: FlightState,
    pub controller: Option<ControllerState>,
    pub cleared: bool,
    pub activity_enabled: bool,
    pub last_update_ms: u64,
    pub flight_started_ms: u64,
    pub voice_status: VoiceStatus,
    pub selected_channel: Value,
    pub guild_channels: Vec<Value>,
    pub speaking: HashSet<String>,
    pub latest_release: Option<String>,
}

impl Bridge {
    pub fn callsign(&self) -> Option<&str> {
        match &self.controller {
            Some(controller) => Some(&controller.station),
            None => self.flight.callsign.as_deref(),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Role {
    Activity,
    Voice,
}

impl Role {
    pub fn tag(self) -> &'static str {
        match self {
            Role::Activity => "activity",
            Role::Voice => "voice",
        }
    }
}

pub struct Session {
    pub client: Arc<RpcClient>,
    pub user: Option<User>,
    pub has_token: bool,
    pub voice_connection_status: Value,
    pub speaking_channel: Option<String>,
}

pub type Slot = Arc<RwLock<Option<Session>>>;

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<RpcConfig>,
    pub bridge: Arc<RwLock<Bridge>>,
    pub activity: Slot,
    pub voice: Slot,
    pub voice_task: Arc<Mutex<Option<JoinHandle<()>>>>,
    pub started: Instant,
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

impl AppState {
    pub fn new(config: RpcConfig) -> Self {
        let bridge = Bridge {
            flight: FlightState::default(),
            controller: None,
            cleared: false,
            activity_enabled: config.activity_enabled,
            last_update_ms: 0,
            flight_started_ms: now_ms(),
            voice_status: VoiceStatus::Unconfigured,
            selected_channel: Value::Null,
            guild_channels: Vec::new(),
            speaking: HashSet::new(),
            latest_release: None,
        };
        Self {
            config: Arc::new(config),
            bridge: Arc::new(RwLock::new(bridge)),
            activity: Slot::default(),
            voice: Slot::default(),
            voice_task: Arc::default(),
            started: Instant::now(),
        }
    }

    pub fn slot(&self, role: Role) -> &Slot {
        match role {
            Role::Activity => &self.activity,
            Role::Voice => &self.voice,
        }
    }

    pub fn client(&self, role: Role) -> Option<Arc<RpcClient>> {
        let slot = self.slot(role).read().unwrap();
        slot.as_ref().map(|session| session.client.clone())
    }

    pub fn user(&self, role: Role) -> Option<User> {
        let slot = self.slot(role).read().unwrap();
        slot.as_ref().and_then(|session| session.user.clone())
    }

    pub fn has_token(&self, role: Role) -> bool {
        let slot = self.slot(role).read().unwrap();
        slot.as_ref().is_some_and(|session| session.has_token)
    }

    pub async fn clear_activity(&self) {
        let Some(client) = self.client(Role::Activity) else {
            return;
        };
        println!("[activity] SET_ACTIVITY null (clear)");
        let args = json!({ "pid": std::process::id(), "activity": null });
        if let Err(err) = client.request(Command::SetActivity, args).await {
            eprintln!("[activity] clear failed: {err:#}");
        }
    }
}
