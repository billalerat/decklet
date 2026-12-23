//! Serves the virtual deck, to the app's own window and to phones or tablets alike.
//!
//! A key press can run commands, so the socket always requires the token, even on
//! localhost: any web page open on this PC can reach a local port.

use std::{collections::HashSet, net::Ipv4Addr, sync::Arc, time::Duration};

use anyhow::Result;
use axum::{
    Router,
    body::Body,
    extract::{
        Path, Query, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderValue, StatusCode, Uri, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Deserialize;
use tokio::{net::TcpListener, sync::broadcast::error::RecvError, task::JoinHandle, time::Instant};
use tokio_util::sync::CancellationToken;

use crate::{
    core::Core,
    model::{DeckInput, Event, Presentation},
};

const HEARTBEAT: Duration = Duration::from_secs(30);
const MAX_MESSAGE_BYTES: usize = 4096;
const STOP_TIMEOUT: Duration = Duration::from_secs(1);

/// Where the page of the virtual deck comes from.
pub enum Assets {
    /// Files embedded in the program: path -> content and MIME type.
    Embedded(Box<dyn Fn(&str) -> Option<(Vec<u8>, String)> + Send + Sync>),
    /// Vite dev server, relayed so that phones can reach it too.
    DevServer(String),
}

struct Context {
    core: Arc<Core>,
    assets: Arc<Assets>,
    token: String,
    stop: CancellationToken,
}

pub struct DeckServer {
    core: Arc<Core>,
    assets: Arc<Assets>,
    token: String,
    running: Option<Running>,
}

struct Running {
    port: u16,
    stop: CancellationToken,
    task: JoinHandle<()>,
}

impl DeckServer {
    pub fn new(core: Arc<Core>, assets: Assets) -> Self {
        let token = core.server_settings().token;
        Self { core, assets: Arc::new(assets), token, running: None }
    }

    pub fn port(&self) -> u16 {
        self.running.as_ref().map_or(0, |running| running.port)
    }

    /// Uses `preferred_port` so that bookmarks keep working, or any free port if it is taken.
    pub async fn start(&mut self, preferred_port: u16, lan_enabled: bool) -> Result<()> {
        self.stop().await;
        let host = if lan_enabled { Ipv4Addr::UNSPECIFIED } else { Ipv4Addr::LOCALHOST };
        let listener = match TcpListener::bind((host, preferred_port)).await {
            Ok(listener) => listener,
            Err(error) => {
                log::info!("port {preferred_port} unavailable ({error}), using another one");
                TcpListener::bind((host, 0)).await?
            }
        };
        let port = listener.local_addr()?.port();
        let stop = CancellationToken::new();
        let context = Arc::new(Context {
            core: Arc::clone(&self.core),
            assets: Arc::clone(&self.assets),
            token: self.token.clone(),
            stop: stop.clone(),
        });
        let router = Router::new()
            .route("/ws", get(open_socket))
            .route("/images/{file}", get(serve_image))
            .fallback(get(serve_page))
            .with_state(context);
        let signal = stop.clone().cancelled_owned();
        let task = tokio::spawn(async move {
            if let Err(error) = axum::serve(listener, router).with_graceful_shutdown(signal).await {
                log::error!("deck server stopped: {error}");
            }
        });
        self.running = Some(Running { port, stop, task });
        Ok(())
    }

    pub async fn stop(&mut self) {
        let Some(mut running) = self.running.take() else { return };
        running.stop.cancel();
        if tokio::time::timeout(STOP_TIMEOUT, &mut running.task).await.is_err() {
            running.task.abort();
        }
    }

    pub fn local_url(&self) -> String {
        self.url_for(Ipv4Addr::LOCALHOST)
    }

    /// Home networks first; virtual adapters (WSL, Docker) usually sit in 172.16-31.
    pub fn lan_urls(&self) -> Vec<String> {
        let mut addresses: Vec<Ipv4Addr> = if_addrs::get_if_addrs()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|interface| match interface.ip() {
                std::net::IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_link_local() => Some(ip),
                _ => None,
            })
            .collect();
        addresses.sort_by_key(|ip| match ip.octets() {
            [192, 168, ..] => 0,
            [10, ..] => 1,
            _ => 2,
        });
        addresses.into_iter().map(|ip| self.url_for(ip)).collect()
    }

    fn url_for(&self, host: Ipv4Addr) -> String {
        format!("http://{host}:{}/?token={}", self.port(), self.token)
    }
}

#[derive(Deserialize)]
struct Access {
    #[serde(default)]
    token: String,
}

impl Access {
    /// Takes the same time wherever the first difference is.
    fn is_granted(&self, expected: &str) -> bool {
        self.token.len() == expected.len()
            && self.token.bytes().zip(expected.bytes()).fold(0, |diff, (a, b)| diff | (a ^ b)) == 0
    }
}

async fn serve_image(
    State(context): State<Arc<Context>>,
    Path(file): Path<String>,
    Query(access): Query<Access>,
) -> Response {
    if !access.is_granted(&context.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Some((data, mime)) = context.core.files().read_image(&file) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let headers = [
        (header::CONTENT_TYPE, mime),
        (header::CACHE_CONTROL, "private, max-age=31536000, immutable"),
        // An SVG opened directly must not run scripts on this origin.
        (header::CONTENT_SECURITY_POLICY, "default-src 'none'; style-src 'unsafe-inline'; sandbox"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ];
    (headers, data).into_response()
}

/// The page itself holds no user data. Only what the virtual deck needs is exposed.
async fn serve_page(State(context): State<Arc<Context>>, uri: Uri) -> Response {
    let path = if uri.path() == "/" { "/deck.html" } else { uri.path() };
    let (data, mime) = match &*context.assets {
        Assets::DevServer(base) => {
            let query = uri.query().map(|query| format!("?{query}")).unwrap_or_default();
            return match proxy(&context, &format!("{base}{path}{query}")).await {
                Ok(response) => response,
                Err(error) => (StatusCode::BAD_GATEWAY, error.to_string()).into_response(),
            };
        }
        Assets::Embedded(read) => {
            let is_asset = path.strip_prefix("/assets/").is_some_and(|name| {
                name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
            });
            match (path == "/deck.html" || is_asset).then(|| read(path)).flatten() {
                Some(asset) => asset,
                None => return StatusCode::NOT_FOUND.into_response(),
            }
        }
    };
    let mut response = data.into_response();
    let headers = response.headers_mut();
    if let Ok(mime) = HeaderValue::from_str(&mime) {
        headers.insert(header::CONTENT_TYPE, mime);
    }
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; connect-src 'self' ws:"),
    );
    response
}

async fn proxy(context: &Context, url: &str) -> Result<Response> {
    let upstream = context.core.http().get(url).send().await?;
    let mut response = Response::builder().status(upstream.status().as_u16());
    if let Some(mime) = upstream.headers().get("content-type") {
        response = response.header("content-type", mime.as_bytes());
    }
    Ok(response.body(Body::from(upstream.bytes().await?))?)
}

async fn open_socket(
    State(context): State<Arc<Context>>,
    Query(access): Query<Access>,
    upgrade: WebSocketUpgrade,
) -> Response {
    if !access.is_granted(&context.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    upgrade
        .max_message_size(MAX_MESSAGE_BYTES)
        .on_upgrade(move |socket| async move {
            let mut held = HashSet::new();
            if let Err(error) = serve_client(socket, &context, &mut held).await {
                log::info!("deck client left: {error}");
            }
            // A phone that loses Wi-Fi mid-press must not leave the key held down.
            for (page_id, position) in held {
                context.core.handle_input(DeckInput::KeyUp { page_id, position });
            }
        })
}

async fn serve_client(
    mut socket: WebSocket,
    context: &Context,
    held: &mut HashSet<(uuid::Uuid, crate::model::Position)>,
) -> Result<()> {
    let mut events = context.core.subscribe();
    send_snapshot(&mut socket, &context.core).await?;
    let mut heartbeat = tokio::time::interval_at(Instant::now() + HEARTBEAT, HEARTBEAT);
    let mut answered = true;

    loop {
        tokio::select! {
            () = context.stop.cancelled() => {
                let _ = socket.send(Message::Close(None)).await;
                return Ok(());
            }
            event = events.recv() => match event {
                Ok(
                    event @ (Event::State { .. }
                    | Event::Feedback { .. }
                    | Event::Catalog { .. }
                    | Event::Displays { .. }
                    | Event::Frames { .. }),
                ) => send(&mut socket, &event).await?,
                Ok(_) => {}
                // Too slow to follow: what matters is the latest state.
                Err(RecvError::Lagged(_)) => send_snapshot(&mut socket, &context.core).await?,
                Err(RecvError::Closed) => return Ok(()),
            },
            _ = heartbeat.tick() => {
                // Drops clients that vanished without closing (sleeping tablet, lost Wi-Fi).
                anyhow::ensure!(answered, "no answer to the last ping");
                answered = false;
                socket.send(Message::Ping(Vec::new().into())).await?;
            }
            message = socket.recv() => match message.transpose()? {
                None | Some(Message::Close(_)) => return Ok(()),
                Some(Message::Pong(_)) => answered = true,
                Some(Message::Text(text)) => match serde_json::from_str::<DeckInput>(&text) {
                    Ok(input) => {
                        let is_valid = match input {
                            DeckInput::KeyDown { page_id, position } => held.insert((page_id, position)),
                            DeckInput::KeyUp { page_id, position } => held.remove(&(page_id, position)),
                            _ => true,
                        };
                        if is_valid {
                            context.core.handle_input(input);
                        }
                    }
                    Err(error) => log::warn!("ignored an invalid deck message: {error}"),
                },
                Some(_) => {}
            },
        }
    }
}

async fn send_snapshot(socket: &mut WebSocket, core: &Core) -> Result<()> {
    let Presentation { actions, displays, frames, .. } = core.presentation();
    send(socket, &Event::Catalog { actions }).await?;
    send(socket, &Event::State { state: core.state() }).await?;
    send(socket, &Event::Frames { frames }).await?;
    send(socket, &Event::Displays { displays }).await
}

async fn send(socket: &mut WebSocket, event: &Event) -> Result<()> {
    Ok(socket.send(Message::Text(serde_json::to_string(event)?.into())).await?)
}

#[cfg(test)]
mod tests {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::{connect_async, tungstenite::Message as Frame};

    use super::*;
    use crate::model::Command;

    struct Bench {
        _folder: tempfile::TempDir,
        core: Arc<Core>,
        server: DeckServer,
    }

    async fn bench() -> Bench {
        let folder = tempfile::tempdir().unwrap();
        let core = Core::open(folder.path().into()).unwrap();
        let assets = Assets::Embedded(Box::new(|path| {
            matches!(path, "/deck.html" | "/assets/deck.js" | "/index.html").then(|| (b"page".into(), "text/html".into()))
        }));
        let mut server = DeckServer::new(Arc::clone(&core), assets);
        server.start(0, false).await.unwrap();
        Bench { _folder: folder, core, server }
    }

    fn socket_url(server: &DeckServer) -> String {
        server.local_url().replace("http://", "ws://").replace("/?", "/ws?")
    }

    async fn next_event(events: &mut tokio::sync::broadcast::Receiver<Event>) -> Event {
        tokio::time::timeout(Duration::from_secs(3), events.recv()).await.unwrap().unwrap()
    }

    #[tokio::test]
    async fn serves_only_the_deck_and_requires_the_token() {
        let Bench { server, .. } = &bench().await;
        let base = format!("http://127.0.0.1:{}", server.port());
        let status = async |path: &str| reqwest::get(format!("{base}{path}")).await.unwrap().status().as_u16();
        assert_eq!(status("/").await, 200);
        assert_eq!(status("/assets/deck.js").await, 200);
        assert_eq!(status("/index.html").await, 404);
        assert_eq!(status("/assets/..%2findex.html").await, 404);
        assert_eq!(status("/images/x.png").await, 401);
        assert_eq!(status(&format!("/images/..%2fsettings.json?token={}", server.token)).await, 404);
        assert!(connect_async(format!("ws://127.0.0.1:{}/ws?token=wrong", server.port())).await.is_err());
    }

    #[tokio::test]
    async fn relays_presses_and_releases_keys_of_lost_clients() {
        let Bench { core, server, .. } = &bench().await;
        let page_id = core.state().active_page_id;
        let position = crate::model::Position { column: 1, row: 1 };
        let action_id = crate::actions::builtin::PAGE.into();
        core.dispatch(Command::KeyAssign { page_id, position, action_id }).unwrap();

        let (mut client, _) = connect_async(socket_url(server)).await.unwrap();
        for expected in ["catalog", "state", "frames", "displays"] {
            let text = client.next().await.unwrap().unwrap().into_text().unwrap();
            assert!(text.starts_with(&format!(r#"{{"type":"{expected}""#)));
        }

        let mut events = core.subscribe();
        client.send(Frame::text("garbage")).await.unwrap();
        let down = serde_json::to_string(&DeckInput::KeyDown { page_id, position }).unwrap();
        client.send(Frame::text(down)).await.unwrap();
        assert!(matches!(next_event(&mut events).await, Event::KeyDown { .. }));
        // The feedback reaches the deck.
        loop {
            let text = client.next().await.unwrap().unwrap().into_text().unwrap();
            if text.contains(r#""outcome":"ok""#) {
                break;
            }
        }
        drop(client);
        while !matches!(next_event(&mut events).await, Event::KeyUp { .. }) {}
    }

    #[tokio::test]
    async fn restarts_on_the_same_port_and_avoids_taken_ones() {
        let Bench { core, mut server, _folder } = bench().await;
        let (client, _) = connect_async(socket_url(&server)).await.unwrap();
        let port = server.port();
        server.start(port, false).await.unwrap();
        assert_eq!(server.port(), port);
        drop(client);
        let mut other = DeckServer::new(core, Assets::DevServer(String::new()));
        other.start(port, false).await.unwrap();
        assert_ne!(other.port(), port);
    }
}
