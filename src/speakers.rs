use serde_json::Value;

pub fn roblox_name(channel: &Value, user_id: &str) -> Option<String> {
    let voice_state = channel["voice_states"]
        .as_array()?
        .iter()
        .find(|state| state["user"]["id"].as_str() == Some(user_id))?;
    let nick = voice_state["nick"].as_str()?;
    let name = nick.split('|').next()?.trim();
    (!name.is_empty()).then(|| name.to_string())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn channel() -> Value {
        json!({ "voice_states": [
            { "nick": "Builderman | Event Staff", "user": { "id": "1" } },
            { "nick": "Shedletsky", "user": { "id": "2" } },
            { "nick": " | Tag only", "user": { "id": "3" } },
        ] })
    }

    #[test]
    fn strips_custom_tag() {
        assert_eq!(roblox_name(&channel(), "1").as_deref(), Some("Builderman"));
        assert_eq!(roblox_name(&channel(), "2").as_deref(), Some("Shedletsky"));
    }

    #[test]
    fn ignores_unknown_or_empty_names() {
        assert_eq!(roblox_name(&channel(), "3"), None);
        assert_eq!(roblox_name(&channel(), "4"), None);
        assert_eq!(roblox_name(&Value::Null, "1"), None);
    }
}
