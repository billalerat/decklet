import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { Command } from '@shared/model';
import type { DeckEvent, EditorApi } from '@shared/protocol';

export const api: EditorApi = {
  getState: () => invoke('get_state'),
  dispatch: (command) => invoke('dispatch', { command }),
  testKey: (pageId, position) => invoke('test_key', { pageId, position }),
  getPresentation: () => invoke('get_presentation'),
  openInspector: (keyId) => invoke('open_inspector', { keyId }),
  reloadPlugins: () => invoke('reload_plugins'),
  installPlugin: () => invoke('install_plugin'),
  openPluginsFolder: () => invoke('open_plugins_folder'),
  getDiscord: () => invoke('get_discord'),
  configureDiscord: (clientId) => invoke('configure_discord', { clientId }),
  loginDiscord: () => invoke('login_discord'),
  logoutDiscord: () => invoke('logout_discord'),
  discordServers: () => invoke('discord_servers'),
  discordChannels: (guildId) => invoke('discord_channels', { guildId }),
  discordSounds: () => invoke('discord_sounds'),
  screenCount: () => invoke('screen_count'),
  openDiscordPortal: () => invoke('open_discord_portal'),
  pickImage: () => invoke('pick_image'),
  pickProgram: () => invoke('pick_program'),
  getServerInfo: () => invoke('get_server_info'),
  setLanEnabled: (enabled) => invoke('set_lan_enabled', { enabled }),
  openVirtualDeck: () => invoke('open_virtual_deck'),
  openConfigFolder: () => invoke('open_config_folder'),
  onEvent: (listener) => {
    const unlisten = listen<DeckEvent>('deck-event', ({ payload }) => listener(payload));
    return () => void unlisten.then((stop) => stop());
  },
};

export type Dispatch = (command: Command) => void;
export const editorImageUrl = (file: string) => convertFileSrc(file, 'decklet-image');
export const errorMessage = (reason: unknown) => (reason instanceof Error ? reason.message : String(reason));
