use std::sync::LazyLock;

use serde::Deserialize;

#[derive(Deserialize)]
pub struct Channel {
    pub position: String,
    pub frequency: String,
    #[serde(rename = "channelId")]
    pub channel_id: String,
}

static CHANNELS: LazyLock<Vec<Channel>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("channels.json")).expect("channels.json is invalid")
});

pub fn by_frequency(frequency: &str) -> Option<&'static Channel> {
    CHANNELS.iter().find(|c| c.frequency == frequency)
}

pub fn by_id(channel_id: &str) -> Option<&'static Channel> {
    CHANNELS.iter().find(|c| c.channel_id == channel_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channels_json_parses() {
        assert!(!CHANNELS.is_empty());
        assert_eq!(by_frequency("118.100").unwrap().position, "IRFD_TWR");
    }
}
