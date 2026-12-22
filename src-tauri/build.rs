fn main() {
    // Declaring the commands puts them under Tauri's permission system: only windows
    // listed in `capabilities/` may call them (the virtual deck window may not).
    let manifest = tauri_build::AppManifest::new().commands(&[
        "get_state",
        "dispatch",
        "test_key",
        "get_presentation",
        "open_inspector",
        "reload_plugins",
        "install_plugin",
        "open_plugins_folder",
        "get_discord",
        "configure_discord",
        "login_discord",
        "logout_discord",
        "discord_servers",
        "discord_channels",
        "discord_sounds",
        "screen_count",
        "open_discord_portal",
        "pick_image",
        "pick_program",
        "get_server_info",
        "set_lan_enabled",
        "open_virtual_deck",
        "open_config_folder",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))
        .expect("tauri-build failed");
}
