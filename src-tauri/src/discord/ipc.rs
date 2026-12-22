//! Local connection to the Discord app: framed JSON over a named pipe.
//! https://docs.discord.com/developers/topics/rpc

use std::{
    collections::HashMap,
    fmt,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    sync::{mpsc, oneshot},
};
use uuid::Uuid;

const HANDSHAKE: u32 = 0;
const FRAME: u32 = 1;
const CLOSE: u32 = 2;
const PING: u32 = 3;
const PONG: u32 = 4;

/// Discord uses the first free name.
const PIPES: u8 = 10;
const MAX_FRAME_BYTES: u32 = 16 * 1024 * 1024;
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

pub trait Stream: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Stream for T {}

/// A refusal from Discord.
#[derive(Debug, Clone)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
}

pub const TOKEN_REFUSED: i64 = 4009;

impl fmt::Display for RpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.code {
            4003 | 4005 => write!(f, "Ce salon n’existe plus, ou tu n’y as pas accès."),
            4006 => write!(f, "Discord refuse cette action : l’autorisation manque."),
            // Discord takes the address from the portal, and complains when there is none.
            5000 if self.message.contains("redirect_uri") => write!(f, "{}", super::oauth::MISSING_REDIRECT),
            5000 if self.message.contains("access_denied") => write!(f, "Tu as refusé la demande dans Discord."),
            5001 => write!(f, "Discord n’a pas pu rejoindre ce salon."),
            _ => write!(f, "Discord a répondu : {} ({})", self.message, self.code),
        }
    }
}

impl std::error::Error for RpcError {}

type Reply = Result<Value, RpcError>;
type Pending = Arc<Mutex<HashMap<String, oneshot::Sender<Reply>>>>;

/// Something Discord says without being asked.
#[derive(Debug)]
pub struct Notification {
    pub event: String,
    pub data: Value,
}

/// Can be cloned: every copy uses the same pipe.
#[derive(Clone)]
pub struct Client {
    frames: mpsc::Sender<(u32, Value)>,
    pending: Pending,
}

/// Opens the pipe of a running Discord. None when Discord is not there.
pub async fn open(name: &str) -> Option<Box<dyn Stream>> {
    for index in 0..PIPES {
        if let Some(stream) = open_pipe(&format!("{name}{index}")).await {
            return Some(stream);
        }
    }
    None
}

#[cfg(windows)]
async fn open_pipe(name: &str) -> Option<Box<dyn Stream>> {
    use tokio::net::windows::named_pipe::ClientOptions;
    let pipe = ClientOptions::new().open(format!(r"\\.\pipe\{name}")).ok()?;
    Some(Box::new(pipe))
}

#[cfg(unix)]
async fn open_pipe(name: &str) -> Option<Box<dyn Stream>> {
    let folder = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"].iter().find_map(std::env::var_os);
    let path = std::path::PathBuf::from(folder.unwrap_or_else(|| "/tmp".into())).join(name);
    Some(Box::new(tokio::net::UnixStream::connect(path).await.ok()?))
}

/// Presents the application to Discord. The channel closes when the connection ends.
pub async fn connect(
    mut stream: Box<dyn Stream>,
    client_id: &str,
) -> Result<(Client, mpsc::Receiver<Notification>)> {
    write_frame(&mut stream, HANDSHAKE, &json!({ "v": 1, "client_id": client_id })).await?;
    let (code, answer) = tokio::time::timeout(HANDSHAKE_TIMEOUT, read_frame(&mut stream))
        .await
        .context("Discord ne répond pas")??;
    if code == CLOSE {
        return Err(close_error(&answer));
    }
    ensure!(answer["evt"] == "READY", "Réponse inattendue de Discord");

    let (mut reader, mut writer) = tokio::io::split(stream);
    let (frames, mut queue) = mpsc::channel::<(u32, Value)>(64);
    let (notify, notifications) = mpsc::channel(256);
    let pending = Pending::default();

    tokio::spawn(async move {
        while let Some((code, payload)) = queue.recv().await {
            if let Err(error) = write_frame(&mut writer, code, &payload).await {
                log::info!("discord pipe closed while writing: {error}");
                break;
            }
        }
        let _ = writer.shutdown().await;
    });

    let (answers, pongs) = (Arc::clone(&pending), frames.downgrade());
    tokio::spawn(async move {
        loop {
            match read_frame(&mut reader).await {
                Ok((FRAME, message)) => dispatch(message, &answers, &notify).await,
                Ok((PING, payload)) => {
                    let Some(frames) = pongs.upgrade() else { break };
                    let _ = frames.send((PONG, payload)).await;
                }
                Ok((CLOSE, reason)) => {
                    log::warn!("discord closed the connection: {}", close_error(&reason));
                    break;
                }
                Ok(_) => {}
                Err(error) => {
                    log::info!("discord pipe closed: {error}");
                    break;
                }
            }
            if notify.is_closed() {
                break;
            }
        }
        // Whoever still waits for an answer gets an error at once.
        answers.lock().unwrap_or_else(PoisonError::into_inner).clear();
    });
    Ok((Client { frames, pending }, notifications))
}

async fn dispatch(message: Value, pending: &Pending, notify: &mpsc::Sender<Notification>) {
    let event = message["evt"].as_str().unwrap_or_default();
    let waiting = message["nonce"]
        .as_str()
        .and_then(|nonce| pending.lock().unwrap_or_else(PoisonError::into_inner).remove(nonce));
    match waiting {
        Some(waiting) => {
            let reply = if event == "ERROR" { Err(rpc_error(&message["data"])) } else { Ok(message["data"].clone()) };
            let _ = waiting.send(reply);
        }
        None if message["cmd"] == "DISPATCH" => {
            let _ = notify.send(Notification { event: event.to_owned(), data: message["data"].clone() }).await;
        }
        None => {}
    }
}

impl Client {
    pub async fn request(&self, command: &str, arguments: Value) -> Result<Value> {
        self.call(json!({ "cmd": command, "args": arguments }), REQUEST_TIMEOUT).await
    }

    /// For requests that wait for the user.
    pub async fn request_slowly(&self, command: &str, arguments: Value, timeout: Duration) -> Result<Value> {
        self.call(json!({ "cmd": command, "args": arguments }), timeout).await
    }

    pub async fn subscribe(&self, event: &str, arguments: Value) -> Result<()> {
        self.call(json!({ "cmd": "SUBSCRIBE", "evt": event, "args": arguments }), REQUEST_TIMEOUT).await.map(drop)
    }

    pub async fn unsubscribe(&self, event: &str, arguments: Value) -> Result<()> {
        self.call(json!({ "cmd": "UNSUBSCRIBE", "evt": event, "args": arguments }), REQUEST_TIMEOUT).await.map(drop)
    }

    async fn call(&self, mut message: Value, timeout: Duration) -> Result<Value> {
        let nonce = Uuid::new_v4().to_string();
        message["nonce"] = nonce.as_str().into();
        let (sender, receiver) = oneshot::channel();
        self.pending().insert(nonce.clone(), sender);
        if self.frames.send((FRAME, message)).await.is_err() {
            self.pending().remove(&nonce);
            bail!("Discord s’est fermé.");
        }
        match tokio::time::timeout(timeout, receiver).await {
            Ok(Ok(reply)) => Ok(reply?),
            Ok(Err(_)) => bail!("Discord s’est fermé."),
            Err(_) => {
                self.pending().remove(&nonce);
                bail!("Discord n’a pas répondu à temps.")
            }
        }
    }

    fn pending(&self) -> std::sync::MutexGuard<'_, HashMap<String, oneshot::Sender<Reply>>> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn rpc_error(data: &Value) -> RpcError {
    RpcError {
        code: data["code"].as_i64().unwrap_or_default(),
        message: data["message"].as_str().unwrap_or("erreur inconnue").to_owned(),
    }
}

fn close_error(data: &Value) -> anyhow::Error {
    let error = rpc_error(data);
    match error.code {
        4000 => anyhow::anyhow!("Discord ne reconnaît pas cet identifiant d’application."),
        4002 => anyhow::anyhow!("Discord demande de patienter avant de réessayer."),
        _ => error.into(),
    }
}

async fn read_frame(stream: &mut (impl AsyncRead + Unpin)) -> Result<(u32, Value)> {
    let code = stream.read_u32_le().await?;
    let length = stream.read_u32_le().await?;
    ensure!(length <= MAX_FRAME_BYTES, "message de {length} octets refusé");
    let mut data = vec![0; length as usize];
    stream.read_exact(&mut data).await?;
    Ok((code, serde_json::from_slice(&data)?))
}

async fn write_frame(stream: &mut (impl AsyncWrite + Unpin), code: u32, payload: &Value) -> Result<()> {
    let payload = serde_json::to_vec(payload)?;
    let mut frame = Vec::with_capacity(payload.len() + 8);
    frame.extend(code.to_le_bytes());
    frame.extend(u32::try_from(payload.len())?.to_le_bytes());
    frame.extend(payload);
    // In one piece: some versions of Discord do not join split frames.
    stream.write_all(&frame).await?;
    Ok(stream.flush().await?)
}
