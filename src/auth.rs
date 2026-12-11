use std::{fs, path::PathBuf, time::Duration};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{
    paths,
    rpc::{Command, RpcClient},
    state::now_ms,
};

const SCOPES: [&str; 3] = ["rpc", "rpc.voice.read", "identify"];
const DEFAULT_EXPIRES_IN: u64 = 604_800;

pub enum TokenExchange {
    AuthServer {
        url: String,
    },
    Local {
        client_id: String,
        client_secret: String,
        redirect_uri: String,
    },
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct User {
    pub id: String,
    pub username: String,
    pub global_name: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct CachedToken {
    access_token: String,
    expires_at: u64,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    expires_in: Option<u64>,
}

fn token_file(key: &str) -> Result<PathBuf> {
    Ok(paths::app_data_dir()?.join(format!("token-{key}.json")))
}

pub fn read_cached_token(key: &str) -> Option<String> {
    let text = fs::read_to_string(token_file(key).ok()?).ok()?;
    let cache: CachedToken = serde_json::from_str(&text).ok()?;
    (now_ms() < cache.expires_at).then_some(cache.access_token)
}

pub fn write_cached_token(key: &str, access_token: &str, expires_in: u64) -> Result<()> {
    fs::create_dir_all(paths::app_data_dir()?)?;
    let cache = CachedToken {
        access_token: access_token.to_string(),
        expires_at: now_ms() + expires_in * 1000,
    };
    fs::write(token_file(key)?, serde_json::to_string(&cache)?)?;
    Ok(())
}

pub fn clear_cached_token(key: &str) {
    if let Ok(file) = token_file(key) {
        let _ = fs::remove_file(file);
    }
}

impl TokenExchange {
    async fn exchange(&self, code: &str) -> Result<TokenResponse> {
        let http = reqwest::Client::new();
        let request = match self {
            TokenExchange::AuthServer { url } => http
                .post(format!("{url}/pilotclient/discord/rpc-token"))
                .json(&json!({ "code": code })),
            TokenExchange::Local {
                client_id,
                client_secret,
                redirect_uri,
            } => http.post("https://discord.com/api/oauth2/token").form(&[
                ("grant_type", "authorization_code"),
                ("code", code),
                ("redirect_uri", redirect_uri.as_str()),
                ("client_id", client_id.as_str()),
                ("client_secret", client_secret.as_str()),
            ]),
        };

        let res = request.send().await?;
        let status = res.status();
        if !status.is_success() {
            let body = res.text().await.unwrap_or_default();
            bail!("token exchange failed: {status} {body}");
        }
        Ok(res.json().await?)
    }
}

pub async fn authenticate(
    client: &RpcClient,
    client_id: &str,
    token_key: &str,
    exchange: &TokenExchange,
) -> Result<User> {
    if let Some(token) = read_cached_token(token_key) {
        match authenticate_with(client, &token).await {
            Ok(user) => return Ok(user),
            Err(err) => eprintln!("[auth:{token_key}] cached token rejected: {err}"),
        }
    }

    let res = client
        .request_with_timeout(
            Command::Authorize,
            json!({ "client_id": client_id, "scopes": SCOPES }),
            Duration::from_secs(120),
        )
        .await?;
    let code = res.data["code"]
        .as_str()
        .context("AUTHORIZE response had no code")?;

    let token = exchange.exchange(code).await?;
    write_cached_token(
        token_key,
        &token.access_token,
        token.expires_in.unwrap_or(DEFAULT_EXPIRES_IN),
    )?;
    authenticate_with(client, &token.access_token).await
}

async fn authenticate_with(client: &RpcClient, access_token: &str) -> Result<User> {
    let res = client
        .request(
            Command::Authenticate,
            json!({ "access_token": access_token }),
        )
        .await?;
    Ok(serde_json::from_value(res.data["user"].clone())?)
}

pub async fn reauthenticate(
    client: &RpcClient,
    client_id: &str,
    token_key: &str,
    exchange: &TokenExchange,
) -> Result<User> {
    clear_cached_token(token_key);
    authenticate(client, client_id, token_key, exchange).await
}
