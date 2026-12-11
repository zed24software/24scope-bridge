use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::{
    io::{ReadHalf, WriteHalf},
    sync::{mpsc, oneshot},
};
use uuid::Uuid;

use crate::ipc::{self, OP_CLOSE, OP_FRAME, OP_HANDSHAKE, Stream};

type Pending = Arc<Mutex<HashMap<String, oneshot::Sender<Response>>>>;

#[derive(Serialize)]
struct Request {
    cmd: Command,
    #[serde(skip_serializing_if = "Option::is_none")]
    evt: Option<&'static str>,
    args: Value,
    nonce: String,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct Response {
    pub cmd: String,
    pub evt: Option<String>,
    pub nonce: Option<String>,
    #[serde(default)]
    pub data: Value,
}

pub struct RpcClient {
    writer: tokio::sync::Mutex<WriteHalf<Stream>>,
    pending: Pending,
}

#[derive(Serialize, Clone, Copy)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Command {
    SetActivity,
    Subscribe,
    Unsubscribe,
    Authorize,
    Authenticate,
    GetSelectedVoiceChannel,
    GetChannels,
    SelectVoiceChannel,
}

pub async fn connect(client_id: &str) -> Result<(RpcClient, mpsc::UnboundedReceiver<Response>)> {
    let mut stream = ipc::open_pipe().await?;
    let handshake = json!({ "v": 1, "client_id": client_id });
    ipc::write_frame(&mut stream, OP_HANDSHAKE, &handshake).await?;

    let (reader, writer) = tokio::io::split(stream);
    let pending: Pending = Arc::default();
    let (events_tx, events_rx) = mpsc::unbounded_channel();

    tokio::spawn({
        let pending = pending.clone();
        async move {
            if let Err(err) = read_loop(reader, pending.clone(), events_tx).await {
                eprintln!("[rpc] reader stopped: {err}");
            }
            pending.lock().unwrap().clear();
        }
    });

    let client = RpcClient {
        writer: tokio::sync::Mutex::new(writer),
        pending,
    };

    Ok((client, events_rx))
}

async fn read_loop(
    mut reader: ReadHalf<Stream>,
    pending: Pending,
    events: mpsc::UnboundedSender<Response>,
) -> Result<()> {
    loop {
        let (op, payload) = tokio::select! {
            frame = ipc::read_frame(&mut reader) => frame?,
            _ = events.closed() => return Ok(()),
        };
        if op == OP_CLOSE {
            bail!("Discord close the connection: {payload}");
        }

        let msg: Response = serde_json::from_value(payload)?;
        if msg.cmd == "DISPATCH" {
            if events.send(msg).is_err() {
                return Ok(());
            }

            continue;
        }

        let Some(nonce) = msg.nonce.clone() else {
            continue;
        };

        // if a request is waiting for the response to this send it
        let waiter = pending.lock().unwrap().remove(&nonce);
        if let Some(tx) = waiter {
            let _ = tx.send(msg);
        }
    }
}

impl RpcClient {
    pub async fn request(&self, cmd: Command, args: Value) -> Result<Response> {
        self.send(cmd, None, args, Duration::from_secs(10)).await
    }

    pub async fn request_with_timeout(&self, cmd: Command, args: Value, timeout: Duration) -> Result<Response> {
        self.send(cmd, None, args, timeout).await
    }

    pub async fn subscribe(&self, evt: &'static str, args: Value) -> Result<Response> {
        self.send(Command::Subscribe, Some(evt), args, Duration::from_secs(10)).await
    }

    pub async fn unsubscribe(&self, evt: &'static str, args: Value) -> Result<Response> {
        self.send(Command::Unsubscribe, Some(evt), args, Duration::from_secs(10)).await
    }

    async fn send(
        &self,
        cmd: Command,
        evt: Option<&'static str>,
        args: Value,
        timeout: Duration,
    ) -> Result<Response> {
        let nonce = Uuid::new_v4().to_string();
        let (tx, rx) = oneshot::channel();
        self.pending.lock().unwrap().insert(nonce.clone(), tx);

        let frame = serde_json::to_value(Request {
            cmd,
            evt,
            args,
            nonce: nonce.clone(),
        })?;
        let mut writer = self.writer.lock().await;
        ipc::write_frame(&mut *writer, OP_FRAME, &frame).await?;
        drop(writer);

        let res = match tokio::time::timeout(timeout, rx).await {
            // Ok from tokio (not timed out) and Ok from the reciver, response arrived
            Ok(Ok(res)) => res,
            // Ok from tokio (not timed out) but Err from receiver, Discord disconnected
            Ok(Err(_)) => bail!("Discord disconnected before responding"),
            // Err from tokio, timed out
            Err(_) => {
                self.pending.lock().unwrap().remove(&nonce);
                bail!("Discord did not respond within {timeout:?}");
            }
        };

        if res.evt.as_deref() == Some("ERROR") {
            bail!("Discord error: {}", res.data);
        }
        Ok(res)
    }
}
