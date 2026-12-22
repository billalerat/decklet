import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { Command } from '@shared/model';
import type { DeckEvent, EditorApi } from '@shared/protocol';

function subscribe<T>(name: string, listener: (payload: T) => void): () => void {
  const unlisten = listen<T>(name, ({ payload }) => listener(payload));
  return () => void unlisten.then((stop) => stop());
}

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
  getPreferences: () => invoke('get_preferences'),
  changePreference: (change) => invoke('change_preference', { change }),
  setDeckOpen: (open) => invoke('set_deck_open', { open }),
  onPreferences: (listener) => subscribe('preferences', listener),
  quit: () => invoke('quit'),
  openConfigFolder: () => invoke('open_config_folder'),
  onEvent: (listener) => subscribe<DeckEvent>('deck-event', listener),
};

export type Dispatch = (command: Command) => void;
export const editorImageUrl = (file: string) => convertFileSrc(file, 'decklet-image');
export const errorMessage = (reason: unknown) => (reason instanceof Error ? reason.message : String(reason));
