use std::{process::exit, sync::Arc, time::Duration};

use axum::{
    Json, Router,
    body::Bytes,
    extract::State,
    http::{HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use tower_http::cors::{AllowOrigin, Any, CorsLayer};

use crate::{
    activity, channels,
    discord::{self, REDIRECT_URI},
    notify,
    rpc::{Command, RpcClient},
    speakers,
    state::{
        AppState, ControllerKind, ControllerState, FlightPhase, FlightState, Role, VoiceStatus,
        now_ms,
    },
    voice_creds::{self, VoiceCredentials},
};

const SERVER_VERSION: &str = "1.0.0";
const ORIGINS: [&str; 5] = [
    "https://zedruc.net",
    "https://24client.zedruc.net",
    "https://24scope.zedruc.net",
    "http://localhost:5173",
    "http://localhost:5174",
];

pub enum ApiError {
    BadRequest(String),
    NotFound(String),
    Unavailable(&'static str),
    Internal(String),
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            ApiError::BadRequest(msg) => (StatusCode::BAD_REQUEST, msg),
            ApiError::NotFound(msg) => (StatusCode::NOT_FOUND, msg),
            ApiError::Unavailable(msg) => (StatusCode::SERVICE_UNAVAILABLE, msg.to_string()),
            ApiError::Internal(msg) => (StatusCode::INTERNAL_SERVER_ERROR, msg),
        };
        let body = json!({ "status": status.as_u16(), "error": message });
        (status, Json(body)).into_response()
    }
}

impl From<anyhow::Error> for ApiError {
    fn from(err: anyhow::Error) -> Self {
        ApiError::Internal(format!("{err:#}"))
    }
}

type ApiResult = Result<Json<Value>, ApiError>;

fn ok() -> Json<Value> {
    Json(json!({ "status": 200 }))
}

fn ok_data(data: impl serde::Serialize) -> Json<Value> {
    Json(json!({ "status": 200, "data": data }))
}

pub fn router(state: AppState) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::list(ORIGINS.map(HeaderValue::from_static)))
        .allow_methods(Any)
        .allow_headers(Any);

    Router::new()
        .route("/", get(root))
        .route("/session", get(session))
        .route("/voice/status", get(voice_status))
        .route(
            "/voice/credentials",
            post(save_voice_credentials).delete(delete_voice_credentials),
        )
        .route("/rpc/select-voice-channel", post(select_voice_channel))
        .route("/rpc/leave-voice-channel", post(leave_voice_channel))
        .route("/rpc/voice-connection-status", get(voice_connection_status))
        .route("/rpc/set-activity", post(set_activity))
        .route("/rpc/current-user", get(current_user))
        .route("/rpc/selected-voice-channel", get(selected_voice_channel))
        .route("/rpc/speaking", get(speaking))
        .route("/channels", get(guild_channels))
        .route("/activity/toggle", post(toggle_activity))
        .route("/state", post(post_state).delete(delete_state))
        .route("/exit", post(exit_app))
        .layer(cors)
        .with_state(state)
}

fn activity_ready(state: &AppState) -> Result<Arc<RpcClient>, ApiError> {
    state
        .client(Role::Activity)
        .ok_or(ApiError::Unavailable("Activity RPC not authenticated"))
}

fn voice_ready(state: &AppState) -> Result<Arc<RpcClient>, ApiError> {
    let connected = state.bridge.read().unwrap().voice_status == VoiceStatus::Connected;
    state
        .client(Role::Voice)
        .filter(|_| connected)
        .ok_or(ApiError::Unavailable(
            "Voice RPC not configured or not authenticated",
        ))
}

async fn root(State(state): State<AppState>) -> Json<Value> {
    Json(json!({
        "status": 200,
        "message": "API online",
        "v": SERVER_VERSION,
        "version": env!("CARGO_PKG_VERSION"),
        "timeOnlineSeconds": state.started.elapsed().as_secs(),
    }))
}

async fn session(State(state): State<AppState>) -> Json<Value> {
    let bridge = state.bridge.read().unwrap();
    ok_data(json!({
        "durationSeconds": now_ms().saturating_sub(bridge.flight_started_ms) / 1000,
        "callsign": bridge.flight.callsign,
        "aircraft": bridge.flight.aircraft,
        "departure": bridge.flight.departure,
        "destination": bridge.flight.destination,
    }))
}

async fn voice_status(State(state): State<AppState>) -> Json<Value> {
    let creds = voice_creds::read();
    ok_data(json!({
        "configured": creds.is_some(),
        "client_id": creds.map(|c| c.client_id),
        "connected": voice_ready(&state).is_ok(),
        "redirect_uri": REDIRECT_URI,
    }))
}

#[derive(Deserialize)]
struct CredentialsBody {
    client_id: Option<String>,
    client_secret: Option<String>,
}

async fn save_voice_credentials(
    State(state): State<AppState>,
    Json(body): Json<CredentialsBody>,
) -> ApiResult {
    let (Some(client_id), Some(client_secret)) = (body.client_id, body.client_secret) else {
        return Err(ApiError::BadRequest(
            "client_id and client_secret required".to_string(),
        ));
    };
    if client_id.is_empty() || client_secret.is_empty() {
        return Err(ApiError::BadRequest(
            "client_id and client_secret required".to_string(),
        ));
    }

    voice_creds::write(&VoiceCredentials {
        client_id,
        client_secret,
    })?;
    discord::restart_voice(&state);
    Ok(Json(json!({
        "status": 200,
        "message": "Voice credentials saved. Connecting...",
    })))
}

async fn delete_voice_credentials(State(state): State<AppState>) -> Json<Value> {
    voice_creds::clear();
    discord::restart_voice(&state);
    ok()
}

#[derive(Deserialize)]
struct SelectChannelBody {
    frequency: Option<String>,
    navigate: Option<bool>,
    timeout: Option<u64>,
}

async fn select_voice_channel(
    State(state): State<AppState>,
    Json(body): Json<SelectChannelBody>,
) -> ApiResult {
    let client = voice_ready(&state)?;
    let frequency = body
        .frequency
        .filter(|f| !f.is_empty())
        .ok_or_else(|| ApiError::BadRequest("frequency required".to_string()))?;
    let entry = channels::by_frequency(&frequency)
        .ok_or_else(|| ApiError::NotFound(format!("unknown frequency: {frequency}")))?;

    let mut args = json!({ "channel_id": entry.channel_id, "force": true });
    if let Some(navigate) = body.navigate {
        args["navigate"] = json!(navigate);
    }
    if let Some(timeout) = body.timeout {
        args["timeout"] = json!(timeout);
    }

    let wait = Duration::from_secs(body.timeout.unwrap_or(0) + 10);
    let res = client
        .request_with_timeout(Command::SelectVoiceChannel, args, wait)
        .await?;
    if res.data["id"].is_string() {
        state.bridge.write().unwrap().selected_channel = res.data.clone();
    }

    let refresh_state = state.clone();
    tokio::spawn(async move {
        discord::refresh_selected_channel(&refresh_state, Role::Voice).await;
    });
    Ok(ok_data(res))
}

async fn leave_voice_channel(State(state): State<AppState>) -> ApiResult {
    let client = voice_ready(&state)?;
    client
        .request(
            Command::SelectVoiceChannel,
            json!({ "channel_id": null, "force": true }),
        )
        .await?;

    {
        let mut bridge = state.bridge.write().unwrap();
        bridge.selected_channel = Value::Null;
        bridge.speaking.clear();
    }
    for role in [Role::Activity, Role::Voice] {
        let state = state.clone();
        tokio::spawn(async move { discord::sync_speaking(&state, role, None).await });
    }
    Ok(ok())
}

async fn voice_connection_status(State(state): State<AppState>) -> ApiResult {
    let status = [Role::Voice, Role::Activity].into_iter().find_map(|role| {
        let slot = state.slot(role).read().unwrap();
        slot.as_ref()
            .map(|session| session.voice_connection_status.clone())
    });
    status
        .map(ok_data)
        .ok_or(ApiError::Unavailable("RPC not authenticated"))
}

#[derive(Deserialize)]
struct SetActivityBody {
    pid: Option<u32>,
    activity: Option<Value>,
}

async fn set_activity(
    State(state): State<AppState>,
    Json(body): Json<SetActivityBody>,
) -> ApiResult {
    let client = activity_ready(&state)?;
    let (Some(pid), Some(activity)) = (body.pid, body.activity) else {
        return Err(ApiError::BadRequest(
            "pid and activity required".to_string(),
        ));
    };
    let res = client
        .request(
            Command::SetActivity,
            json!({ "pid": pid, "activity": activity }),
        )
        .await?;
    Ok(ok_data(res))
}

async fn current_user(State(state): State<AppState>) -> ApiResult {
    activity_ready(&state)?;
    Ok(ok_data(state.user(Role::Activity)))
}

async fn guild_channels(State(state): State<AppState>) -> Json<Value> {
    let bridge = state.bridge.read().unwrap();
    ok_data(&bridge.guild_channels)
}

async fn selected_voice_channel(State(state): State<AppState>) -> ApiResult {
    if !state.has_token(Role::Activity) {
        voice_ready(&state)?;
    }
    let bridge = state.bridge.read().unwrap();
    Ok(ok_data(&bridge.selected_channel))
}

async fn speaking(State(state): State<AppState>) -> Json<Value> {
    let own_id = state
        .user(Role::Voice)
        .or_else(|| state.user(Role::Activity))
        .map(|user| user.id)
        .unwrap_or_default();
    let bridge = state.bridge.read().unwrap();
    let tx = !own_id.is_empty() && bridge.speaking.contains(&own_id);
    let rx = bridge.speaking.iter().any(|id| *id != own_id);
    let mut speakers: Vec<String> = bridge
        .speaking
        .iter()
        .filter(|id| **id != own_id)
        .filter_map(|id| speakers::roblox_name(&bridge.selected_channel, id))
        .collect();
    speakers.sort();
    ok_data(json!({ "tx": tx, "rx": rx, "speakers": speakers }))
}

#[derive(Deserialize)]
struct ToggleBody {
    enabled: Option<bool>,
}

async fn toggle_activity(State(state): State<AppState>, body: Bytes) -> Json<Value> {
    let requested = serde_json::from_slice::<ToggleBody>(&body)
        .ok()
        .and_then(|b| b.enabled);
    let enabled = activity::set_enabled(&state, requested).await;
    Json(json!({ "status": 200, "activityEnabled": enabled }))
}

async fn delete_state(State(state): State<AppState>) -> Json<Value> {
    let enabled = {
        let mut bridge = state.bridge.write().unwrap();
        bridge.flight = FlightState::default();
        bridge.controller = None;
        bridge.cleared = true;
        bridge.activity_enabled
    };
    if enabled {
        state.clear_activity().await;
    }
    ok()
}

#[derive(Deserialize)]
struct StateUpdate {
    altitude: Option<f64>,
    heading: Option<f64>,
    groundspeed: Option<f64>,
    phase: Option<FlightPhase>,
    callsign: Option<String>,
    aircraft: Option<String>,
    departure: Option<String>,
    destination: Option<String>,
    controller: Option<ControllerInput>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ControllerInput {
    station: String,
    kind: Option<String>,
    aircraft_count: Option<f64>,
    started_at: Option<f64>,
}

async fn post_state(State(state): State<AppState>, Json(input): Json<StateUpdate>) -> Json<Value> {
    let now = now_ms();
    let mut bridge = state.bridge.write().unwrap();
    bridge.cleared = false;
    bridge.last_update_ms = now;

    if let Some(c) = input.controller {
        let same_station = bridge
            .controller
            .as_ref()
            .is_some_and(|old| old.station == c.station);
        if !same_station {
            bridge.flight = FlightState::default();
        }
        bridge.controller = Some(ControllerState {
            kind: if c.kind.as_deref() == Some("ground") {
                ControllerKind::Ground
            } else {
                ControllerKind::Area
            },
            aircraft_count: c.aircraft_count.unwrap_or(0.0).max(0.0) as u32,
            started_at_ms: c
                .started_at
                .filter(|ms| *ms > 0.0)
                .map(|ms| ms as u64)
                .unwrap_or(now),
            station: c.station,
        });
        return ok();
    }

    bridge.controller = None;
    if input.callsign.is_some() && input.callsign != bridge.flight.callsign {
        bridge.flight = FlightState::default();
        bridge.flight_started_ms = now;
    }

    let flight = &mut bridge.flight;
    flight.altitude = input.altitude.or(flight.altitude);
    flight.heading = input.heading.or(flight.heading);
    flight.groundspeed = input.groundspeed.or(flight.groundspeed);
    flight.phase = input.phase.or(flight.phase);
    flight.callsign = input.callsign.or(flight.callsign.take());
    flight.aircraft = input.aircraft.or(flight.aircraft.take());
    flight.departure = input.departure.or(flight.departure.take());
    flight.destination = input.destination.or(flight.destination.take());

    ok()
}

async fn exit_app() -> Json<Value> {
    tokio::spawn(async {
        if let Err(err) = notify::show("24Scope Bridge", "24Scope Bridge is closing") {
            eprintln!("[bridge] could not show notification: {err}");
        }

        tokio::time::sleep(Duration::from_millis(2000)).await;
        exit(0);
    });
    ok_data(json!({
        "message": "exiting",
    }))
}
