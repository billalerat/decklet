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
        "open_config_folder",
        "get_preferences",
        "change_preference",
        "set_deck_open",
        "quit",
        "search_icons",
        "get_icon_sources",
        "use_icon",
        "add_icon_folder",
        "remove_icon_folder",
        "get_program_icon",
        "get_sound_choices",
        "get_sensors",
        "set_processor_access",
        "open_driver_page",
        "get_elgato_profiles",
        "import_elgato_profile",
        "import_file",
        "get_applications",
    ]);
    // Without `supportedOS`, Windows ignores the transparency of the window that receives touches.
    let windows = tauri_build::WindowsAttributes::new().app_manifest(include_str!("app.manifest"));
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest).windows_attributes(windows))
        .expect("tauri-build failed");
}
