use std::{sync::Arc, time::Instant};

use anyhow::Result;
use tao::{
    event::{Event, StartCause},
    event_loop::{ControlFlow, EventLoopBuilder},
};
use tokio::sync::mpsc::UnboundedSender;
use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder,
    menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem},
};

use super::{Action, REFRESH_INTERVAL, TrayCommand, View, load_rgba_icon, perform};
use crate::state::AppState;

enum UserEvent {
    Menu(MenuEvent),
}

struct Items {
    menu: Menu,
    discord: MenuItem,
    voice: MenuItem,
    channel: MenuItem,
    callsign: MenuItem,
    activity: CheckMenuItem,
    reauth: MenuItem,
    data_dir: MenuItem,
    updates: MenuItem,
    exit: MenuItem,
}

impl Items {
    fn new() -> Result<Self> {
        let items = Self {
            menu: Menu::new(),
            discord: MenuItem::new("Discord: Disconnected", false, None),
            voice: MenuItem::new("Voice: Not configured", false, None),
            channel: MenuItem::new("Channel: None", false, None),
            callsign: MenuItem::new("Callsign: —", false, None),
            activity: CheckMenuItem::new("Activity", true, false, None),
            reauth: MenuItem::new("Re-authenticate Discord", true, None),
            data_dir: MenuItem::new("Open data folder", true, None),
            updates: MenuItem::new("Check for updates", true, None),
            exit: MenuItem::new("Exit", true, None),
        };
        items.menu.append_items(&[
            &items.discord,
            &items.voice,
            &items.channel,
            &items.callsign,
            &PredefinedMenuItem::separator(),
            &items.activity,
            &items.reauth,
            &items.data_dir,
            &PredefinedMenuItem::separator(),
            &items.updates,
            &PredefinedMenuItem::separator(),
            &items.exit,
        ])?;
        Ok(items)
    }

    fn action_for(&self, id: &MenuId) -> Option<Action> {
        if id == self.activity.id() {
            Some(Action::ToggleActivity)
        } else if id == self.reauth.id() {
            Some(Action::Reauthenticate)
        } else if id == self.data_dir.id() {
            Some(Action::OpenDataDir)
        } else if id == self.updates.id() {
            Some(Action::Updates)
        } else if id == self.exit.id() {
            Some(Action::Exit)
        } else {
            None
        }
    }

    fn apply(&self, view: &View) {
        self.discord.set_text(&view.discord);
        self.voice.set_text(&view.voice);
        self.channel.set_text(&view.channel);
        self.callsign.set_text(&view.callsign);
        self.activity.set_text(view.activity_label());
        self.activity.set_checked(view.activity);
        self.updates.set_text(&view.updates);
    }
}

fn build_tray(items: &Items) -> Result<TrayIcon> {
    let (rgba, width, height) = load_rgba_icon()?;
    Ok(TrayIconBuilder::new()
        .with_menu(Box::new(items.menu.clone()))
        .with_tooltip("24Scope Bridge")
        .with_icon(Icon::from_rgba(rgba, width, height)?)
        .build()?)
}

pub fn run(state: AppState, commands: UnboundedSender<TrayCommand>) -> ! {
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    MenuEvent::set_event_handler(Some(Arc::new(move |event| {
        let _ = proxy.send_event(UserEvent::Menu(event));
    })));

    let items = match Items::new() {
        Ok(items) => Some(items),
        Err(err) => {
            eprintln!("[tray] could not build menu: {err:#}");
            None
        }
    };
    let mut tray: Option<TrayIcon> = None;
    let mut shown: Option<View> = None;

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::WaitUntil(Instant::now() + REFRESH_INTERVAL);
        let Some(items) = &items else {
            return;
        };

        match event {
            Event::NewEvents(StartCause::Init) => match build_tray(items) {
                Ok(icon) => {
                    tray = Some(icon);
                    println!("[tray] started");
                }
                Err(err) => eprintln!("[tray] failed to start: {err:#}"),
            },
            Event::UserEvent(UserEvent::Menu(event)) => {
                if let Some(action) = items.action_for(&event.id) {
                    perform(action, shown.as_ref(), &commands);
                }
            }
            _ => {}
        }

        if tray.is_none() {
            return;
        }
        let view = View::from_state(&state);
        if shown.as_ref() != Some(&view) {
            items.apply(&view);
            shown = Some(view);
        }
    })
}
