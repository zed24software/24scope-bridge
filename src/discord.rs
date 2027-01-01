use std::{sync::Arc, time::Duration};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::{
    auth::{self, TokenExchange, User},
    rpc::{self, Command, Response, RpcClient},
    speakers,
    state::{AppState, Role, Session, VoiceStatus},
    voice_creds::{self, VoiceCredentials},
};

pub const GUILD_ID: &str = "919656909563371600";
pub const REDIRECT_URI: &str = "http://localhost:57331/callback";

const RECONNECT_DELAY: Duration = Duration::from_secs(5);
const SPEAKING_EVENTS: [&str; 2] = ["SPEAKING_START", "SPEAKING_STOP"];
const SESSION_EVENTS: [&str; 3] = [
    "VOICE_CONNECTION_STATUS",
    "VOICE_CHANNEL_SELECT",
    "CURRENT_USER_UPDATE",
];
const SETUP_HINT: &str = "The error above is caused by not properly setting up your own Discord application, please follow the instructions in voice setup window which you can open by clicking the \"VCE STP\" button in 24Scope Pilot Mode.";

enum Ended {
    Disconnected,
    AuthFailed,
}

pub async fn run_activity(state: AppState) {
    loop {
        if let Err(err) = session(&state, Role::Activity, None).await {
            eprintln!("[activity] {err:#}");
        }
        end_session(&state, Role::Activity);
        tokio::time::sleep(RECONNECT_DELAY).await;
    }
}

pub fn restart_voice(state: &AppState) {
    let mut task = state.voice_task.lock().unwrap();
    if let Some(handle) = task.take() {
        handle.abort();
    }
    end_session(state, Role::Voice);

    match voice_creds::read() {
        Some(creds) => {
            state.bridge.write().unwrap().voice_status = VoiceStatus::Connecting;
            *task = Some(tokio::spawn(run_voice(state.clone(), creds)));
        }
        None => state.bridge.write().unwrap().voice_status = VoiceStatus::Unconfigured,
    }
}

async fn run_voice(state: AppState, creds: VoiceCredentials) {
    loop {
        state.bridge.write().unwrap().voice_status = VoiceStatus::Connecting;
        let result = session(&state, Role::Voice, Some(&creds)).await;
        end_session(&state, Role::Voice);
        match result {
            Ok(Ended::AuthFailed) => {
                state.bridge.write().unwrap().voice_status = VoiceStatus::Failed;
                return;
            }
            Ok(Ended::Disconnected) => {}
            Err(err) => eprintln!("[voice] {err:#}"),
        }
        tokio::time::sleep(RECONNECT_DELAY).await;
    }
}

fn exchange_for(state: &AppState, creds: Option<&VoiceCredentials>) -> TokenExchange {
    match creds {
        Some(creds) => TokenExchange::Local {
            client_id: creds.client_id.clone(),
            client_secret: creds.client_secret.clone(),
            redirect_uri: REDIRECT_URI.to_string(),
        },
        None => TokenExchange::AuthServer {
            url: state.config.auth_server.clone(),
        },
    }
}

async fn session(state: &AppState, role: Role, creds: Option<&VoiceCredentials>) -> Result<Ended> {
    let tag = role.tag();
    let client_id = match creds {
        Some(creds) => creds.client_id.clone(),
        None => state.config.client_id.clone(),
    };

    let (client, mut events) = rpc::connect(&client_id).await?;
    let ready_user = wait_for_ready(&mut events).await?;
    println!("[{tag}] Discord ready, starting auth");

    let client = Arc::new(client);
    let exchange = exchange_for(state, creds);
    let (user, has_token) = match auth::authenticate(&client, &client_id, tag, &exchange).await {
        Ok(user) => {
            println!("[{tag}] authenticated");
            (Some(user), true)
        }
        Err(err) => {
            eprintln!("[{tag}] auth failed: {err:#}");
            eprintln!("\n=========\n\n{SETUP_HINT}\n\n=========\n");
            if role == Role::Voice {
                return Ok(Ended::AuthFailed);
            }
            println!("[{tag}] falling back to authless mode");
            println!("[!] Voice channel switching will NOT work until you go through the voice setup");
            (ready_user, false)
        }
    };

    *state.slot(role).write().unwrap() = Some(Session {
        client: client.clone(),
        user,
        has_token,
        voice_connection_status: Value::Null,
        speaking_channel: None,
    });

    if has_token {
        subscribe_session_events(&client, tag).await;
    }

    match role {
        Role::Activity => {
            let enabled = state.bridge.read().unwrap().activity_enabled;
            if !enabled {
                state.clear_activity().await;
            }
            if has_token {
                refresh_selected_channel(state, role).await;
            }
        }
        Role::Voice => {
            state.bridge.write().unwrap().voice_status = VoiceStatus::Connected;
            load_guild_channels(state, &client).await;
            refresh_selected_channel(state, role).await;
        }
    }

    while let Some(event) = events.recv().await {
        handle_event(state, role, event).await;
    }
    println!("[{tag}] Discord disconnected");
    Ok(Ended::Disconnected)
}

async fn wait_for_ready(events: &mut UnboundedReceiver<Response>) -> Result<Option<User>> {
    loop {
        match events.recv().await {
            Some(event) if event.evt.as_deref() == Some("READY") => {
                return Ok(serde_json::from_value(event.data["user"].clone()).ok());
            }
            Some(_) => continue,
            None => bail!("Discord disconnected before READY"),
        }
    }
}

fn end_session(state: &AppState, role: Role) {
    let had_session = state.slot(role).write().unwrap().take().is_some();
    if had_session {
        state.bridge.write().unwrap().speaking.clear();
    }
}

async fn subscribe_session_events(client: &RpcClient, tag: &str) {
    for evt in SESSION_EVENTS {
        if let Err(err) = client.subscribe(evt, json!({})).await {
            eprintln!("[{tag}] {evt} subscribe failed: {err:#}");
        }
    }
}

async fn load_guild_channels(state: &AppState, client: &RpcClient) {
    match client
        .request(Command::GetChannels, json!({ "guild_id": GUILD_ID }))
        .await
    {
        Ok(res) => {
            let channels = res.data["channels"].as_array().cloned().unwrap_or_default();
            state.bridge.write().unwrap().guild_channels = channels;
        }
        Err(err) => eprintln!("[voice] GET_CHANNELS failed: {err:#}"),
    }
}

async fn handle_event(state: &AppState, role: Role, event: Response) {
    let Some(evt) = event.evt.as_deref() else {
        return;
    };
    match evt {
        "VOICE_CONNECTION_STATUS" => {
            if let Some(session) = state.slot(role).write().unwrap().as_mut() {
                session.voice_connection_status = event.data;
            }
        }
        "CURRENT_USER_UPDATE" => {
            let Ok(user) = serde_json::from_value::<User>(event.data) else {
                return;
            };
            if let Some(session) = state.slot(role).write().unwrap().as_mut() {
                session.user = Some(user);
            }
        }
        "VOICE_CHANNEL_SELECT" => refresh_selected_channel(state, role).await,
        "SPEAKING_START" => {
            if let Some(id) = user_id(&event.data) {
                let unknown = {
                    let mut bridge = state.bridge.write().unwrap();
                    let unknown = speakers::roblox_name(&bridge.selected_channel, &id).is_none();
                    bridge.speaking.insert(id);
                    unknown
                };
                if unknown {
                    refresh_selected_channel(state, role).await;
                }
            }
        }
        "SPEAKING_STOP" => {
            if let Some(id) = user_id(&event.data) {
                state.bridge.write().unwrap().speaking.remove(&id);
            }
        }
        _ => {}
    }
}

fn user_id(data: &Value) -> Option<String> {
    match &data["user_id"] {
        Value::String(id) => Some(id.clone()),
        Value::Number(id) => Some(id.to_string()),
        _ => None,
    }
}

pub async fn refresh_selected_channel(state: &AppState, role: Role) {
    let Some(client) = state.client(role) else {
        return;
    };
    match client
        .request(Command::GetSelectedVoiceChannel, json!({}))
        .await
    {
        Ok(res) => {
            let channel_id = res.data["id"].as_str().map(str::to_string);
            state.bridge.write().unwrap().selected_channel = res.data;
            sync_speaking(state, role, channel_id).await;
        }
        Err(err) => eprintln!("[{}] GET_SELECTED_VOICE_CHANNEL failed: {err:#}", role.tag()),
    }
}

pub async fn sync_speaking(state: &AppState, role: Role, channel: Option<String>) {
    let Some(client) = state.client(role) else {
        return;
    };
    let previous = {
        let mut slot = state.slot(role).write().unwrap();
        let Some(session) = slot.as_mut() else {
            return;
        };
        if session.speaking_channel == channel {
            return;
        }
        std::mem::replace(&mut session.speaking_channel, channel.clone())
    };
    state.bridge.write().unwrap().speaking.clear();

    if let Some(old) = previous {
        for evt in SPEAKING_EVENTS {
            let _ = client.unsubscribe(evt, json!({ "channel_id": old })).await;
        }
    }
    if let Some(new) = channel {
        for evt in SPEAKING_EVENTS {
            if let Err(err) = client.subscribe(evt, json!({ "channel_id": new })).await {
                eprintln!("[{}] {evt} subscribe failed: {err:#}", role.tag());
            }
        }
    }
}

pub async fn reauthenticate_activity(state: &AppState) -> Result<()> {
    let client = state
        .client(Role::Activity)
        .context("Discord not connected")?;
    let exchange = exchange_for(state, None);
    let user = auth::reauthenticate(&client, &state.config.client_id, "activity", &exchange).await?;

    let was_authorized = state.has_token(Role::Activity);
    if let Some(session) = state.activity.write().unwrap().as_mut() {
        session.user = Some(user);
        session.has_token = true;
    }
    if !was_authorized {
        subscribe_session_events(&client, "activity").await;
    }
    refresh_selected_channel(state, Role::Activity).await;
    println!("[activity] re-authenticated");
    Ok(())
}
