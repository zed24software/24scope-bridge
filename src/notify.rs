use notify_rust::{Notification, error::Result};

const APP_NAME: &str = "24Scope Bridge";
#[cfg(windows)]
const APP_ID: &str = "ZedSoftware.24ScopeBridge";

pub fn show(summary: &str, body: &str) -> Result<()> {
    let mut notification = Notification::new();
    notification.appname(APP_NAME).summary(summary).body(body);
    #[cfg(windows)]
    match register_app_id() {
        Ok(()) => {
            notification.app_id(APP_ID);
        }
        Err(err) => eprintln!("[notify] could not register app ID: {err}"),
    }
    notification.show().map(|_| ())
}

#[cfg(windows)]
fn register_app_id() -> windows_registry::Result<()> {
    windows_registry::CURRENT_USER
        .create(format!(r"Software\Classes\AppUserModelId\{APP_ID}"))?
        .set_string("DisplayName", APP_NAME)
}
