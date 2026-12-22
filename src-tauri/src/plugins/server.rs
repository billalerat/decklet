//! The port given to plugins: WebSocket of the SDK, and files of the property inspectors.
//!
//! The SDK has no password. What protects the socket from the other programs and web pages of
//! this PC is the registration identifier: random, new at each start, and known only by the
//! plugin or page it was made for.

use std::{path::PathBuf, sync::Arc, time::Duration};

use anyhow::{Context, Result};
use axum::{
    Router,
    extract::{
        Path, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Deserialize;
use serde_json::Value;
use tokio::{net::TcpListener, sync::mpsc};
use uuid::Uuid;

use super::{PluginHost, manifest};

const REGISTRATION_TIMEOUT: Duration = Duration::from_secs(10);
/// Images travel inside the messages.
const MAX_MESSAGE_BYTES: usize = 32 * 1024 * 1024;
pub const QUEUE: usize = 4096;

/// A web page of a plugin, and what its connection function receives.
pub struct ServedPage {
    pub root: PathBuf,
    pub entry: String,
    pub arguments: Vec<String>,
}

pub fn serve(host: &Arc<PluginHost>, listener: TcpListener) {
    let router = Router::new()
        .route("/", get(open_socket))
        .route("/files/{session}/{*path}", get(serve_file))
        // Browsers ask for it with every page.
        .route("/favicon.ico", get(async || StatusCode::NO_CONTENT))
        .with_state(Arc::clone(host));
    tokio::spawn(async move {
        if let Err(error) = axum::serve(listener, router).await {
            log::error!("plugin server stopped: {error}");
        }
    });
}

#[derive(Deserialize)]
struct Hello {
    event: String,
    uuid: String,
}

async fn open_socket(State(host): State<Arc<PluginHost>>, upgrade: WebSocketUpgrade) -> Response {
    upgrade.max_message_size(MAX_MESSAGE_BYTES).max_frame_size(MAX_MESSAGE_BYTES).on_upgrade(async move |socket| {
        if let Err(error) = serve_client(&host, socket).await {
            log::info!("plugin connection ended: {error:#}");
        }
    })
}

async fn serve_client(host: &Arc<PluginHost>, mut socket: WebSocket) -> Result<()> {
    let hello = tokio::time::timeout(REGISTRATION_TIMEOUT, socket.recv()).await.context("no registration")?;
    let hello: Hello = serde_json::from_str(hello.context("closed at once")??.to_text()?)?;
    let session: Uuid = hello.uuid.parse()?;
    let (sender, mut queue) = mpsc::channel::<String>(QUEUE);
    let peer = host.connect(&hello.event, session, sender).context("unknown registration")?;

    let result: Result<()> = async {
        loop {
            tokio::select! {
                // None: the host dropped this client.
                message = queue.recv() => match message {
                    Some(message) => socket.send(Message::Text(message.into())).await?,
                    None => return Ok(()),
                },
                message = socket.recv() => match message.transpose()? {
                    None | Some(Message::Close(_)) => return Ok(()),
                    Some(Message::Text(text)) => match serde_json::from_str::<Value>(&text) {
                        Ok(message) => host.receive(&peer, message),
                        Err(error) => log::warn!("invalid message from {peer:?}: {error}"),
                    },
                    Some(_) => {}
                },
            }
        }
    }
    .await;
    host.disconnect(&peer, session);
    result
}

async fn serve_file(State(host): State<Arc<PluginHost>>, Path((session, path)): Path<(Uuid, String)>) -> Response {
    let Some(page) = host.page(session) else { return StatusCode::NOT_FOUND.into_response() };
    let Some(file) = manifest::resolve(&page.root, &path) else { return StatusCode::NOT_FOUND.into_response() };
    let Ok(mut data) = tokio::fs::read(&file).await else { return StatusCode::NOT_FOUND.into_response() };
    let mime = mime_guess::from_path(&file).first_or_octet_stream();
    let mime = match mime.type_().as_str() {
        "text" => format!("{}; charset=utf-8", mime.essence_str()),
        _ => mime.essence_str().to_owned(),
    };
    if path.trim_start_matches('/') == page.entry.trim_start_matches('/') {
        data.extend(connection_script(&page.arguments).into_bytes());
    }
    ([(header::CONTENT_TYPE, mime.as_str()), (header::CACHE_CONTROL, "no-store")], data).into_response()
}

/// The official software calls this function once the page is loaded. A page from another origin
/// cannot be called from the editor, so the call is added to the page itself.
fn connection_script(arguments: &[String]) -> String {
    // Pages rely on the dark background of the official software. `:where` lets their own style win.
    const STYLE: &str = "<style>:where(html) { color-scheme: dark; background: #1a1c1f; color: #eceef0; }</style>";
    let arguments = serde_json::to_string(arguments).unwrap_or_default().replace('<', "\\u003c");
    format!("\n{STYLE}\n<script>{}</script>\n", include_str!("connect.js").replace("__ARGUMENTS__", &arguments))
}
