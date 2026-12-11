use ksni::{
    MenuItem, ToolTip, TrayMethods,
    menu::{CheckmarkItem, StandardItem},
};
use tokio::sync::mpsc::UnboundedSender;

use super::{Action, REFRESH_INTERVAL, TrayCommand, View, load_rgba_icon, perform};
use crate::state::AppState;

struct BridgeTray {
    view: View,
    icon: Option<ksni::Icon>,
    commands: UnboundedSender<TrayCommand>,
}

impl BridgeTray {
    fn perform(&mut self, action: Action) {
        perform(action, Some(&self.view), &self.commands);
    }

    fn status_item(label: &str) -> MenuItem<Self> {
        StandardItem {
            label: label.to_string(),
            enabled: false,
            ..Default::default()
        }
        .into()
    }

    fn action_item(label: &str, action: Action) -> MenuItem<Self> {
        StandardItem {
            label: label.to_string(),
            activate: Box::new(move |tray: &mut Self| tray.perform(action)),
            ..Default::default()
        }
        .into()
    }
}

impl ksni::Tray for BridgeTray {
    fn id(&self) -> String {
        "24scope-bridge".to_string()
    }

    fn title(&self) -> String {
        "24Scope Bridge".to_string()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        self.icon.iter().cloned().collect()
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: "24Scope Bridge".to_string(),
            ..Default::default()
        }
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        vec![
            Self::status_item(&self.view.discord),
            Self::status_item(&self.view.voice),
            Self::status_item(&self.view.channel),
            Self::status_item(&self.view.callsign),
            MenuItem::Separator,
            CheckmarkItem {
                label: self.view.activity_label().to_string(),
                checked: self.view.activity,
                activate: Box::new(|tray: &mut Self| tray.perform(Action::ToggleActivity)),
                ..Default::default()
            }
            .into(),
            Self::action_item("Re-authenticate Discord", Action::Reauthenticate),
            Self::action_item("Open data folder", Action::OpenDataDir),
            MenuItem::Separator,
            Self::action_item(&self.view.updates, Action::Updates),
            MenuItem::Separator,
            Self::action_item("Exit", Action::Exit),
        ]
    }
}

fn load_icon() -> Option<ksni::Icon> {
    match load_rgba_icon() {
        Ok((mut data, width, height)) => {
            for pixel in data.chunks_exact_mut(4) {
                pixel.rotate_right(1);
            }
            Some(ksni::Icon {
                width: width as i32,
                height: height as i32,
                data,
            })
        }
        Err(err) => {
            eprintln!("[tray] could not load icon: {err:#}");
            None
        }
    }
}

async fn serve_tray(state: AppState, commands: UnboundedSender<TrayCommand>) {
    let tray = BridgeTray {
        view: View::from_state(&state),
        icon: load_icon(),
        commands,
    };
    let handle = match tray.spawn().await {
        Ok(handle) => handle,
        Err(err) => {
            eprintln!("[tray] failed to start: {err}");
            return;
        }
    };
    println!("[tray] started");

    let mut shown = View::from_state(&state);
    let mut ticker = tokio::time::interval(REFRESH_INTERVAL);
    loop {
        ticker.tick().await;
        let view = View::from_state(&state);
        if view == shown {
            continue;
        }
        shown = view.clone();
        if handle.update(move |tray| tray.view = view).await.is_none() {
            eprintln!("[tray] stopped");
            return;
        }
    }
}

pub fn run(state: AppState, commands: UnboundedSender<TrayCommand>) -> ! {
    match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime.block_on(serve_tray(state, commands)),
        Err(err) => eprintln!("[tray] could not start runtime: {err}"),
    }
    loop {
        std::thread::park();
    }
}
