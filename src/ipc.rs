use anyhow::{Result, bail};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub const OP_HANDSHAKE: u32 = 0;
pub const OP_FRAME: u32 = 1;
pub const OP_CLOSE: u32 = 2;

#[cfg(windows)]
pub type Stream = tokio::net::windows::named_pipe::NamedPipeClient;

#[cfg(unix)]
pub type Stream = tokio::net::UnixStream;

pub async fn write_frame<W: AsyncWrite + Unpin>(w: &mut W, op: u32, payload: &Value) -> Result<()> {
    let body = serde_json::to_vec(payload)?;
    let mut packet = Vec::with_capacity(8 + body.len());
    packet.extend_from_slice(&op.to_le_bytes());
    packet.extend_from_slice(&(body.len() as u32).to_le_bytes());
    packet.extend_from_slice(&body);
    w.write_all(&packet).await?;
    Ok(())
}

pub async fn read_frame<R: AsyncRead + Unpin>(r: &mut R) -> Result<(u32, Value)> {
    let mut header = [0u8; 8];
    r.read_exact(&mut header).await?;
    let op = u32::from_le_bytes(header[0..4].try_into()?);
    let len = u32::from_le_bytes(header[4..8].try_into()?) as usize;

    let mut body = vec![0u8; len];
    r.read_exact(&mut body).await?;
    Ok((op, serde_json::from_slice(&body)?))
}

#[cfg(windows)]
pub async fn open_pipe() -> Result<Stream> {
    use tokio::net::windows::named_pipe::ClientOptions;
    for i in 0..10 {
        let path = format!(r"\\.\pipe\discord-ipc-{i}");
        println!("Trying pipe {path}");
        if let Ok(pipe) = ClientOptions::new().open(&path) {
            return Ok(pipe);
        }
    }

    bail!("No Discord IPC pipe found")
}

#[cfg(unix)]
pub async fn open_pipe() -> Result<Stream> {
    let bases: Vec<String> = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"]
        .iter()
        .filter_map(|key| std::env::var(key).ok())
        .chain(std::iter::once("/tmp".to_string()))
        .collect();

    for i in 0..10 {
        for base in &bases {
            let path = std::path::Path::new(base).join(format!("discord-ipc-{i}"));
            if let Ok(stream) = tokio::net::UnixStream::connect(&path).await {
                return Ok(stream);
            }
        }
    }

    bail!("No Discord IPC pipe found")
}