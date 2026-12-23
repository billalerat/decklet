mod actions;
mod auto_profile;
mod core;
mod deck_window;
mod discord;
mod elgato;
mod imports;
mod library;
mod model;
mod pc;
mod pictures;
mod plugins;
mod preferences;
mod press;
mod screens;
mod server;
#[cfg(windows)]
mod startup;
mod store;
mod timers;
#[cfg(windows)]
mod touch;
#[cfg(windows)]
mod windows_list;

use std::{path::PathBuf, sync::Arc, time::Duration};

use anyhow::{Context, Result};
use base64::{Engine, prelude::BASE64_STANDARD};
use qrcode::{QrCode, render::svg};
use serde::Serialize;
use tauri::{
    AppHandle, Emitter, Manager, RunEvent, State, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
    async_runtime::Mutex,
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    webview::NewWindowResponse,
};
use tauri_plugin_dialog::{DialogExt, FileDialogBuilder};

use crate::{
    core::Core,
    deck_window::DeckWindow,
    discord::{DiscordState, Endpoints, Named, Sound},
    library::Library,
    model::{Command, DeckState, Event, Icon, Position, Presentation},
    plugins::{Folders, PageOpener, PluginHost},
    server::{Assets, DeckServer},
};

const EDITOR: &str = "editor";
const EVENT: &str = "deck-event";
const IMAGE_SCHEME: &str = "decklet-image";

type Reply<T = ()> = Result<T, String>;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ServerInfo {
    lan_enabled: bool,
    /// One per LAN address, empty while LAN access is off.
    lan_urls: Vec<LanUrl>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LanUrl {
    url: String,
    qr_code: String,
}

#[tauri::command]
fn get_state(core: State<'_, Arc<Core>>) -> DeckState {
    core.state()
}

#[tauri::command]
fn dispatch(core: State<'_, Arc<Core>>, command: Command) -> Reply {
    core.dispatch(command)
}

/// Runs a key from the editor, and returns what happened.
#[tauri::command]
async fn test_key(core: State<'_, Arc<Core>>, page_id: uuid::Uuid, position: Position) -> Reply<String> {
    core.test_key(page_id, position).await
}

#[tauri::command]
fn get_presentation(core: State<'_, Arc<Core>>) -> Presentation {
    core.presentation()
}

/// Address of the settings page of a plugin key. None when it has none.
#[tauri::command]
fn open_inspector(plugins: State<'_, Arc<PluginHost>>, key_id: uuid::Uuid) -> Option<String> {
    plugins.open_inspector(key_id)
}

#[tauri::command]
async fn reload_plugins(plugins: State<'_, Arc<PluginHost>>) -> Reply {
    plugins.reload().await;
    Ok(())
}

/// Opens a file picker, then installs the chosen package. Returns the name of the plugin.
#[tauri::command]
async fn install_plugin(
    app: AppHandle,
    window: WebviewWindow,
    plugins: State<'_, Arc<PluginHost>>,
) -> Reply<Option<String>> {
    let dialog = app.dialog().file().set_parent(&window).set_title("Choisir un plugin");
    let dialog = dialog.add_filter("Plugins Stream Deck", &["streamDeckPlugin", "zip"]);
    let Some(path) = pick_file(dialog, "test.streamDeckPlugin").await? else { return Ok(None) };
    plugins.install(path).await.map(Some).map_err(|error| format!("{error:#}"))
}

#[tauri::command]
fn open_plugins_folder(plugins: State<'_, Arc<PluginHost>>) -> Reply {
    open::that_detached(plugins.user_folder()).map_err(|error| error.to_string())
}

/// Opens a file picker and copies the chosen image in the config folder. None when cancelled.
#[tauri::command]
async fn pick_image(app: AppHandle, window: WebviewWindow, core: State<'_, Arc<Core>>) -> Reply<Option<Icon>> {
    let dialog = app.dialog().file().set_parent(&window).set_title("Choisir une icône");
    let dialog = dialog.add_filter("Images", &["png", "jpg", "jpeg", "gif", "webp", "svg"]);
    let Some(path) = pick_file(dialog, "icon.png").await? else { return Ok(None) };
    core.files().import_image(&path).map(Some).map_err(|error| error.to_string())
}

#[tauri::command]
async fn pick_program(app: AppHandle, window: WebviewWindow) -> Reply<Option<String>> {
    let dialog = app.dialog().file().set_parent(&window).set_title("Choisir un programme ou un fichier");
    Ok(pick_file(dialog, "program.exe").await?.map(|path| path.to_string_lossy().into_owned()))
}

async fn pick_file(dialog: FileDialogBuilder<tauri::Wry>, test_name: &str) -> Reply<Option<PathBuf>> {
    pick(dialog, Picked::File, test_name).await
}

enum Picked {
    File,
    Folder,
}

async fn pick(dialog: FileDialogBuilder<tauri::Wry>, what: Picked, _test_name: &str) -> Reply<Option<PathBuf>> {
    // Native dialogs cannot be driven by the end-to-end tests. Not compiled in release builds.
    #[cfg(debug_assertions)]
    if let Some(folder) = std::env::var_os("DECKLET_TEST_PICK") {
        return Ok(Some(PathBuf::from(folder).join(_test_name)));
    }
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let answer = move |path| {
        let _ = sender.send(path);
    };
    match what {
        Picked::File => dialog.pick_file(answer),
        Picked::Folder => dialog.pick_folder(answer),
    }
    match receiver.await.ok().flatten() {
        Some(path) => path.into_path().map(Some).map_err(|error| error.to_string()),
        None => Ok(None),
    }
}

#[tauri::command]
async fn get_server_info(core: State<'_, Arc<Core>>, server: State<'_, Mutex<DeckServer>>) -> Reply<ServerInfo> {
    let lan_enabled = core.server_settings().lan_enabled;
    server_info(&*server.lock().await, lan_enabled).map_err(|error| error.to_string())
}

#[tauri::command]
async fn set_lan_enabled(
    core: State<'_, Arc<Core>>,
    server: State<'_, Mutex<DeckServer>>,
    enabled: bool,
) -> Reply<ServerInfo> {
    let mut server = server.lock().await;
    let port = match server.port() {
        0 => core.server_settings().port,
        port => port,
    };
    server.start(port, enabled).await.map_err(|error| error.to_string())?;
    core.set_lan_enabled(enabled);
    server_info(&server, enabled).map_err(|error| error.to_string())
}

fn server_info(server: &DeckServer, lan_enabled: bool) -> Result<ServerInfo> {
    let urls = if lan_enabled { server.lan_urls() } else { Vec::new() };
    let lan_urls = urls.into_iter().map(|url| Ok(LanUrl { qr_code: qr_code(&url)?, url })).collect::<Result<_>>()?;
    Ok(ServerInfo { lan_enabled, lan_urls })
}

fn qr_code(text: &str) -> Result<String> {
    let image = QrCode::new(text).map_err(anyhow::Error::msg)?.render::<svg::Color>().min_dimensions(320, 320).build();
    Ok(format!("data:image/svg+xml;base64,{}", BASE64_STANDARD.encode(image)))
}

#[tauri::command]
fn open_config_folder(core: State<'_, Arc<Core>>) -> Reply {
    open::that_detached(core.files().root()).map_err(|error| error.to_string())
}

#[tauri::command]
fn get_discord(core: State<'_, Arc<Core>>) -> DiscordState {
    core.discord().state()
}

/// Saves the identifier of the user's Discord application, then asks for their agreement.
#[tauri::command]
fn configure_discord(core: State<'_, Arc<Core>>, client_id: String) -> Reply {
    core.discord().configure(&client_id)
}

#[tauri::command]
fn login_discord(core: State<'_, Arc<Core>>) {
    core.discord().login();
}

#[tauri::command]
fn logout_discord(core: State<'_, Arc<Core>>) {
    core.discord().logout();
}

#[tauri::command]
async fn discord_servers(core: State<'_, Arc<Core>>) -> Reply<Vec<Named>> {
    core.discord().servers().await
}

#[tauri::command]
async fn discord_channels(core: State<'_, Arc<Core>>, guild_id: String) -> Reply<Vec<Named>> {
    core.discord().voice_channels(&guild_id).await
}

#[tauri::command]
async fn discord_sounds(core: State<'_, Arc<Core>>) -> Reply<Vec<Sound>> {
    core.discord().sounds().await
}

#[tauri::command]
async fn open_discord_portal() -> Reply<String> {
    actions::open_url::open("https://discord.com/developers/applications").await
}

/// How many screens this PC has.
#[tauri::command]
fn screen_count() -> usize {
    actions::discord::screen_count()
}

/// The end-to-end tests talk to a fake Discord. Not compiled in release builds.
fn discord_endpoints() -> Endpoints {
    #[cfg(debug_assertions)]
    if let (Ok(pipe), Ok(api)) = (std::env::var("DECKLET_DISCORD_PIPE"), std::env::var("DECKLET_DISCORD_API")) {
        return Endpoints { pipe, api };
    }
    Endpoints::default()
}

/// Separate data folder, for tests or a portable install.
fn custom_home() -> Option<PathBuf> {
    std::env::var_os("DECKLET_HOME").map(PathBuf::from)
}

fn with_data_folder<'a>(
    builder: WebviewWindowBuilder<'a, tauri::Wry, AppHandle>,
) -> WebviewWindowBuilder<'a, tauri::Wry, AppHandle> {
    match custom_home() {
        Some(home) => builder.data_directory(home.join("webview")),
        None => builder,
    }
}

/// Runs the plugins that are web pages in windows that are never shown.
struct HiddenWindows(AppHandle);

impl PageOpener for HiddenWindows {
    fn open(&self, label: &str, url: &str) -> Result<()> {
        let url: Url = url.parse()?;
        let origin = url.origin();
        let builder = WebviewWindowBuilder::new(&self.0, label, WebviewUrl::External(url))
            .visible(false)
            .skip_taskbar(true)
            .focused(false)
            .on_navigation(move |target| target.origin() == origin);
        with_data_folder(builder).build()?;
        Ok(())
    }

    fn close(&self, label: &str) {
        if let Some(window) = self.0.get_webview_window(label) {
            let _ = window.destroy();
        }
    }
}

fn plugin_folders(app: &tauri::App, home: &std::path::Path) -> Folders {
    // During development, the folder of the project: no build needed after a change.
    let bundled = if cfg!(debug_assertions) {
        Some(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../plugins"))
    } else {
        app.path().resource_dir().ok().map(|folder| folder.join("plugins"))
    };
    Folders { bundled, user: home.join("plugins"), logs: home.join("logs") }
}

/// Brings the editor back, or opens it again after it was closed.
fn show_editor(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(EDITOR) {
        let _ = window.unminimize();
        let _ = window.set_focus();
        return;
    }
    let app = app.clone();
    // Creating a window while Windows waits for the answer to a click would block both.
    tauri::async_runtime::spawn(async move {
        let port = app.state::<Arc<PluginHost>>().port();
        if let Err(error) = open_editor(&app, port) {
            log::error!("editor not opened: {error:#}");
        }
    });
}

/// The icon next to the clock.
fn add_tray(app: &AppHandle) -> Result<()> {
    let menu = Menu::with_items(
        app,
        &[
            &MenuItem::with_id(app, "editor", "Ouvrir Decklet", true, None::<&str>)?,
            &MenuItem::with_id(app, "deck", "Afficher ou masquer le deck", true, None::<&str>)?,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, "quit", "Quitter", true, None::<&str>)?,
        ],
    )?;
    let icon = app.default_window_icon().context("no icon")?.clone();
    TrayIconBuilder::new()
        .icon(icon)
        .tooltip("Decklet")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show_editor(tray.app_handle());
            }
        })
        .on_menu_event(|app, event| match event.id().as_ref() {
            "editor" => show_editor(app),
            "deck" => {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    let is_open = app.state::<Arc<Core>>().deck_settings().is_open;
                    if let Err(error) = deck_window::set_open(&app, !is_open).await {
                        log::error!("deck not shown: {error:#}");
                    }
                });
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .build(app)?;
    Ok(())
}

fn open_editor(app: &AppHandle, plugin_port: u16) -> Result<()> {
    let builder = WebviewWindowBuilder::new(app, EDITOR, WebviewUrl::App("index.html".into()))
        .title("Decklet")
        .inner_size(1320.0, 800.0)
        .min_inner_size(1000.0, 600.0)
        // Tauri would otherwise intercept drag and drop inside the page.
        .disable_drag_drop_handler()
        .on_navigation(|url| {
            matches!(url.scheme(), "tauri") || matches!(url.host_str(), Some("tauri.localhost" | "localhost"))
        })
        // Property inspectors open their own pages in a window, and web sites in the browser.
        .on_new_window(move |url, _| {
            if url.host_str() == Some("127.0.0.1") && url.port() == Some(plugin_port) {
                return NewWindowResponse::Allow;
            }
            tauri::async_runtime::spawn(async move {
                if let Err(error) = actions::open_url::open(url.as_str()).await {
                    log::warn!("address not opened: {error}");
                }
            });
            NewWindowResponse::Deny
        });
    with_data_folder(builder).build()?;
    Ok(())
}

fn setup(app: &mut tauri::App) -> Result<()> {
    let handle = app.handle().clone();
    let home = match custom_home() {
        Some(home) => home,
        None => app.path().config_dir()?.join("Decklet"),
    };
    let core = Core::open_with(home.join("config"), discord_endpoints())?;

    let assets = match app.config().build.dev_url.as_ref().filter(|_| tauri::is_dev()) {
        Some(url) => Assets::DevServer(url.as_str().trim_end_matches('/').to_owned()),
        None => {
            let resolver = app.asset_resolver();
            Assets::Embedded(Box::new(move |path| {
                resolver.get(path.to_owned()).map(|asset| (asset.bytes, asset.mime_type))
            }))
        }
    };
    let mut server = DeckServer::new(Arc::clone(&core), assets);
    let settings = core.server_settings();
    tauri::async_runtime::block_on(server.start(settings.port, settings.lan_enabled))
        .context("Le serveur du deck virtuel ne démarre pas")?;

    let mut events = core.subscribe();
    let window = handle.clone();
    tauri::async_runtime::spawn(async move {
        use tokio::sync::broadcast::error::RecvError;
        loop {
            match events.recv().await {
                Ok(event) => {
                    if let Err(error) = window.emit_to(EDITOR, EVENT, event) {
                        log::warn!("event not sent to the editor: {error}");
                    }
                }
                Err(RecvError::Lagged(_)) => {
                    let state = window.state::<Arc<Core>>().state();
                    let _ = window.emit_to(EDITOR, EVENT, Event::State { state });
                }
                Err(RecvError::Closed) => break,
            }
        }
    });
    tauri::async_runtime::spawn(Arc::clone(&core).save_loop());

    tauri::async_runtime::block_on(async {
        discord::start(&core);
        pc::start(&core);
        timers::start(&core);
        tokio::spawn(auto_profile::watch(Arc::clone(&core)));
    });

    let folders = plugin_folders(app, &home);
    let pages = Box::new(HiddenWindows(handle.clone()));
    let plugins = tauri::async_runtime::block_on(PluginHost::start(Arc::clone(&core), folders, pages))?;
    let plugin_port = plugins.port();

    app.manage(core);
    app.manage(Mutex::new(server));
    app.manage(plugins);
    app.manage(DeckWindow::default());
    app.manage(Arc::new(Library::default()));
    add_tray(&handle)?;
    tauri::async_runtime::spawn(deck_window::watch(handle.clone()));
    // Windows started Decklet by itself: the deck is enough.
    if is_started_hidden(std::env::args()) {
        return Ok(());
    }
    open_editor(&handle, plugin_port)
}

#[cfg(windows)]
fn is_started_hidden(mut arguments: impl Iterator<Item = String>) -> bool {
    arguments.any(|argument| argument == startup::HIDDEN)
}

#[cfg(not(windows))]
fn is_started_hidden(_: impl Iterator<Item = String>) -> bool {
    false
}

pub fn run() {
    // The same program, started as an administrator for one job.
    #[cfg(windows)]
    if let Some(code) = pc::processor::run_job(&std::env::args().collect::<Vec<_>>()) {
        std::process::exit(code);
    }
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn,decklet_lib=info")).init();

    let mut builder = tauri::Builder::default();
    if custom_home().is_none() {
        // Must be the first plugin. A second launch shows the window of the first one.
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, arguments, _| {
            if !is_started_hidden(arguments.into_iter()) {
                show_editor(app);
            }
        }));
    }
    let app = builder
        .plugin(tauri_plugin_dialog::init())
        .register_asynchronous_uri_scheme_protocol(IMAGE_SCHEME, |context, request, responder| {
            let app = context.app_handle().clone();
            // Packs are read from the disk: the windows must not wait for it.
            tauri::async_runtime::spawn_blocking(move || {
                let path = percent_encoding::percent_decode_str(request.uri().path().trim_start_matches('/')).decode_utf8_lossy();
                // Masks are only drawn when the image says that any page may read it.
                let response = tauri::http::Response::builder().header("Access-Control-Allow-Origin", "*");
                let response = match library::commands::read(&app, &path) {
                    Some((data, mime)) => {
                        response.header("Content-Type", mime).header("Cache-Control", "max-age=86400").body(data)
                    }
                    None => response.status(404).body(Vec::new()),
                };
                responder.respond(response.expect("the response is always well formed"));
            });
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            dispatch,
            test_key,
            get_presentation,
            open_inspector,
            reload_plugins,
            install_plugin,
            open_plugins_folder,
            get_discord,
            configure_discord,
            login_discord,
            logout_discord,
            discord_servers,
            discord_channels,
            discord_sounds,
            screen_count,
            open_discord_portal,
            pick_image,
            pick_program,
            get_server_info,
            set_lan_enabled,
            open_config_folder,
            preferences::get_preferences,
            preferences::change_preference,
            preferences::set_deck_open,
            preferences::quit,
            library::commands::search_icons,
            library::commands::get_icon_sources,
            library::commands::use_icon,
            library::commands::add_icon_folder,
            library::commands::remove_icon_folder,
            library::commands::get_program_icon,
            pc::commands::get_sound_choices,
            pc::commands::get_sensors,
            pc::commands::set_processor_access,
            pc::commands::open_driver_page,
            imports::get_elgato_profiles,
            imports::import_elgato_profile,
            imports::import_file,
            imports::get_applications,
        ])
        .on_window_event(|window, event| {
            let app = window.app_handle();
            match (window.label(), event) {
                (EDITOR, WindowEvent::Destroyed) if !app.state::<Arc<Core>>().keeps_running() => app.exit(0),
                (deck_window::LABEL, WindowEvent::CloseRequested { .. }) => {
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move { deck_window::set_open(&app, false).await });
                }
                #[cfg(windows)]
                (deck_window::LABEL, WindowEvent::Resized(_)) => {
                    if let Ok(deck) = window.hwnd() {
                        touch::resize(deck.0 as isize);
                    }
                }
                _ => {}
            }
        })
        .setup(|app| {
            setup(app).map_err(|error| {
                alert("Decklet ne peut pas démarrer", &format!("{error:#}"));
                error.into()
            })
        })
        .build(tauri::generate_context!())
        .expect("error while building the app");

    app.run(|app, event| {
        // No code: the last window was closed. Decklet then stays next to the clock.
        if let RunEvent::ExitRequested { code: None, api, .. } = &event
            && app.try_state::<Arc<Core>>().is_some_and(|core| core.keeps_running())
        {
            api.prevent_exit();
        }
        if let RunEvent::Exit = event {
            if let Some(plugins) = app.try_state::<Arc<PluginHost>>() {
                let _ = tauri::async_runtime::block_on(async {
                    tokio::time::timeout(Duration::from_secs(1), plugins.stop_all()).await
                });
            }
            let Some(core) = app.try_state::<Arc<Core>>() else { return };
            if let Err(error) = core.flush() {
                log::error!("last save failed: {error:#}");
                // Only a failure at this point loses changes, so only this one interrupts the user.
                alert("Modifications non enregistrées", &format!("{error:#}"));
            }
        }
    });
}

fn alert(title: &str, message: &str) {
    rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title(title).set_description(message).show();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn describes_lan_access() {
        let folder = tempfile::tempdir().unwrap();
        let core = Core::open(folder.path().into()).unwrap();
        // Bound to localhost: opening a public port would make Windows ask about the firewall.
        let mut server = DeckServer::new(core, Assets::Embedded(Box::new(|_| None)));
        server.start(0, false).await.unwrap();
        assert!(server_info(&server, false).unwrap().lan_urls.is_empty());
        for lan in server_info(&server, true).unwrap().lan_urls {
            assert!(lan.url.contains(&format!(":{}/?token=", server.port())) && !lan.url.contains("127.0.0.1"));
            let svg = BASE64_STANDARD.decode(lan.qr_code.split_once("base64,").unwrap().1).unwrap();
            assert!(String::from_utf8(svg).unwrap().contains("<svg"));
        }
    }
}
