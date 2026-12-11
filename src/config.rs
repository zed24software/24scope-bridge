use serde::Deserialize;

#[derive(Deserialize)]
pub struct RpcConfig {
    pub client_id: String,
    pub auth_server: String,
    pub activity_enabled: bool,
}

pub fn load() -> RpcConfig {
    serde_json::from_str(include_str!("rpc-config.json")).expect("rpc-config.json is invalid")
}