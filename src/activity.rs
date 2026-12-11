use std::time::Duration;

use serde::Serialize;
use serde_json::json;

use crate::{
    rpc::Command,
    state::{AppState, Bridge, ControllerKind, FlightPhase, Role, now_ms},
};

const UPDATE_INTERVAL: Duration = Duration::from_secs(10);
const IDLE_TIMEOUT_MS: u64 = 10 * 60 * 1000;

#[derive(Serialize, Debug, PartialEq)]
pub struct Activity {
    details: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    state: Option<String>,
    timestamps: Timestamps,
}

#[derive(Serialize, Debug, PartialEq)]
struct Timestamps {
    start: u64,
}

pub async fn run(state: AppState) {
    let mut ticker = tokio::time::interval(UPDATE_INTERVAL);
    loop {
        ticker.tick().await;
        let Some(client) = state.client(Role::Activity) else {
            continue;
        };
        let activity = {
            let bridge = state.bridge.read().unwrap();
            if !bridge.activity_enabled || bridge.cleared {
                continue;
            }
            build_activity(&bridge, now_ms())
        };

        let args = json!({ "pid": std::process::id(), "activity": activity });
        println!("[activity] SET_ACTIVITY {}", args["activity"]);
        if let Err(err) = client.request(Command::SetActivity, args).await {
            eprintln!("[activity] update failed: {err:#}");
        }
    }
}

pub async fn set_enabled(state: &AppState, requested: Option<bool>) -> bool {
    let enabled = {
        let mut bridge = state.bridge.write().unwrap();
        bridge.activity_enabled = requested.unwrap_or(!bridge.activity_enabled);
        bridge.activity_enabled
    };
    if !enabled {
        state.clear_activity().await;
    }
    enabled
}

fn phase_label(phase: FlightPhase) -> &'static str {
    match phase {
        FlightPhase::Climb => "↑ Climbing",
        FlightPhase::Cruise => "Cruising",
        FlightPhase::Descent => "↓ Descending",
        FlightPhase::Approach => "On Approach",
        FlightPhase::Ground => "On the ground",
    }
}

fn non_empty(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|s| !s.is_empty())
}

fn thousands(value: f64) -> String {
    let rounded = value.round() as i64;
    let digits = rounded.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    if rounded < 0 {
        out.push('-');
    }
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub fn build_activity(bridge: &Bridge, now: u64) -> Activity {
    if bridge.last_update_ms > 0 && now.saturating_sub(bridge.last_update_ms) > IDLE_TIMEOUT_MS {
        return Activity {
            details: "Idling".to_string(),
            state: None,
            timestamps: Timestamps {
                start: bridge.flight_started_ms,
            },
        };
    }

    if let Some(controller) = &bridge.controller {
        let place = match controller.kind {
            ControllerKind::Ground => "on the ground",
            ControllerKind::Area => "in airspace",
        };
        return Activity {
            details: format!("Controlling {}", controller.station),
            state: Some(format!("{} aircraft {place}", controller.aircraft_count)),
            timestamps: Timestamps {
                start: controller.started_at_ms,
            },
        };
    }

    let flight = &bridge.flight;
    let mut parts = Vec::new();
    if let Some(altitude) = flight.altitude {
        parts.push(format!("ALT {}ft", thousands(altitude)));
    }
    if let Some(heading) = flight.heading {
        parts.push(format!("HDG {heading}°"));
    }
    if let Some(groundspeed) = flight.groundspeed {
        parts.push(format!("GS {groundspeed}kt"));
    }
    let details = if parts.is_empty() {
        phase_label(flight.phase.unwrap_or(FlightPhase::Ground)).to_string()
    } else {
        parts.join("  |  ")
    };

    let route = match (non_empty(&flight.departure), non_empty(&flight.destination)) {
        (Some(dep), Some(dest)) => Some(format!("{dep} → {dest}")),
        _ => None,
    };
    let aircraft = non_empty(&flight.aircraft);

    let state = match non_empty(&flight.callsign) {
        Some(callsign) => {
            let mut text = callsign.to_string();
            if let Some(aircraft) = aircraft {
                text.push_str(&format!(" · {aircraft}"));
            }
            if let Some(route) = &route {
                text.push_str(&format!(" · {route}"));
            }
            text
        }
        None => route
            .or(aircraft.map(str::to_string))
            .unwrap_or_else(|| "Preparing to fly...".to_string()),
    };

    Activity {
        details,
        state: Some(state),
        timestamps: Timestamps {
            start: bridge.flight_started_ms,
        },
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use serde_json::Value;

    use super::*;
    use crate::state::{ControllerState, FlightState, VoiceStatus};

    fn bridge() -> Bridge {
        Bridge {
            flight: FlightState::default(),
            controller: None,
            cleared: false,
            activity_enabled: true,
            last_update_ms: 1_000,
            flight_started_ms: 500,
            voice_status: VoiceStatus::Unconfigured,
            selected_channel: Value::Null,
            guild_channels: Vec::new(),
            speaking: HashSet::new(),
            latest_release: None,
        }
    }

    #[test]
    fn formats_thousands() {
        assert_eq!(thousands(0.0), "0");
        assert_eq!(thousands(999.0), "999");
        assert_eq!(thousands(35000.0), "35,000");
        assert_eq!(thousands(1234567.4), "1,234,567");
        assert_eq!(thousands(-1500.0), "-1,500");
    }

    #[test]
    fn flight_activity() {
        let mut b = bridge();
        b.flight.altitude = Some(35000.0);
        b.flight.heading = Some(90.0);
        b.flight.groundspeed = Some(450.0);
        b.flight.callsign = Some("DAL123".into());
        b.flight.aircraft = Some("A320".into());
        b.flight.departure = Some("IRFD".into());
        b.flight.destination = Some("ITKO".into());

        let activity = build_activity(&b, 2_000);
        assert_eq!(activity.details, "ALT 35,000ft  |  HDG 90°  |  GS 450kt");
        assert_eq!(activity.state.as_deref(), Some("DAL123 · A320 · IRFD → ITKO"));
        assert_eq!(activity.timestamps.start, 500);
    }

    #[test]
    fn empty_flight_uses_phase_and_placeholder() {
        let activity = build_activity(&bridge(), 2_000);
        assert_eq!(activity.details, "On the ground");
        assert_eq!(activity.state.as_deref(), Some("Preparing to fly..."));
    }

    #[test]
    fn controller_activity() {
        let mut b = bridge();
        b.controller = Some(ControllerState {
            station: "IRFD_TWR".into(),
            kind: ControllerKind::Area,
            aircraft_count: 3,
            started_at_ms: 42,
        });
        let activity = build_activity(&b, 2_000);
        assert_eq!(activity.details, "Controlling IRFD_TWR");
        assert_eq!(activity.state.as_deref(), Some("3 aircraft in airspace"));
        assert_eq!(activity.timestamps.start, 42);
    }

    #[test]
    fn idle_after_timeout() {
        let activity = build_activity(&bridge(), 1_000 + IDLE_TIMEOUT_MS + 1);
        assert_eq!(activity.details, "Idling");
        assert_eq!(activity.state, None);
    }
}
