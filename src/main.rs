#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod activity;
mod api;
mod auth;
mod channels;
mod config;
mod discord;
mod ipc;
mod paths;
mod rpc;
mod state;
mod tray;
mod updates;
mod voice_creds;

use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use crate::{state::AppState, tray::TrayCommand};

const BRIDGE_PORT: u16 = 57330;

fn main() {
    if let Err(err) = paths::rename_legacy_dir() {
        eprintln!("[paths] {err:#}");
    }

    let state = AppState::new(config::load());
    let (commands_tx, commands_rx) = unbounded_channel();

    let runtime_state = state.clone();
    std::thread::spawn(move || {
        let runtime = match tokio::runtime::Runtime::new() {
            Ok(runtime) => runtime,
            Err(err) => {
                eprintln!("[bridge] could not start async runtime: {err}");
                std::process::exit(1);
            }
        };
        if let Err(err) = runtime.block_on(serve(runtime_state, commands_rx)) {
            eprintln!("[bridge] {err:#}");
            std::process::exit(1);
        }
    });

    tray::run(state, commands_tx)
}

async fn serve(state: AppState, commands: UnboundedReceiver<TrayCommand>) -> anyhow::Result<()> {
    tokio::spawn(updates::check(state.clone()));
    tokio::spawn(discord::run_activity(state.clone()));
    discord::restart_voice(&state);
    tokio::spawn(activity::run(state.clone()));
    tokio::spawn(handle_tray_commands(state.clone(), commands));

    let listener = tokio::net::TcpListener::bind(("127.0.0.1", BRIDGE_PORT)).await?;
    println!("24Scope Bridge listening on 127.0.0.1:{BRIDGE_PORT}");
    tokio::task::spawn_blocking(notify_running);
    axum::serve(listener, api::router(state)).await?;
    Ok(())
}

fn notify_running() {
    if let Err(err) = notify_rust::Notification::new()
        .summary("24Scope Bridge")
        .body("24Scope Bridge is running in the system tray.")
        .show()
    {
        eprintln!("[bridge] could not show notification: {err}");
    }
}

async fn handle_tray_commands(state: AppState, mut commands: UnboundedReceiver<TrayCommand>) {
    while let Some(command) = commands.recv().await {
        let state = state.clone();
        match command {
            TrayCommand::ToggleActivity => {
                activity::set_enabled(&state, None).await;
            }
            TrayCommand::Reauthenticate => {
                tokio::spawn(async move {
                    if let Err(err) = discord::reauthenticate_activity(&state).await {
                        eprintln!("[activity] re-auth failed: {err:#}");
                    }
                });
            }
            TrayCommand::CheckForUpdates => {
                tokio::spawn(updates::check(state));
            }
        }
    }
}
