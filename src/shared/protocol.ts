import type { PluginAction } from './actions';
import type { Command, DeckState, Position } from './model';

export type Outcome = 'ok' | 'alert';

/** What a plugin shows on a key. The user's own title and icon come first. */
export interface Display {
  keyId: string;
  title: string;
  /** Data URL. */
  image: string | null;
  showTitle: boolean;
  titleAlignment: 'top' | 'middle' | 'bottom';
  titleColor: string;
}

export interface PluginInfo {
  id: string;
  name: string;
  version: string;
  author: string;
  status: 'starting' | 'running' | 'failing' | 'stopped';
  message: string;
}

export interface Presentation {
  actions: PluginAction[];
  displays: Display[];
  plugins: PluginInfo[];
}

export interface Named {
  id: string;
  name: string;
}

export interface DiscordAudio {
  volume: number;
  deviceId: string;
  devices: Named[];
}

/** Mirrors `DiscordState` in `src-tauri/src/discord/mod.rs`. */
export interface DiscordState {
  link: 'notConfigured' | 'offline' | 'connecting' | 'loggedOut' | 'authorizing' | 'connected';
  clientId: string;
  user: string;
  error: string;
  voice: { mute: boolean; deaf: boolean; pushToTalk: boolean; input: DiscordAudio; output: DiscordAudio } | null;
  channelId: string | null;
  /** The others in this channel. */
  people: { id: string; name: string; volume: number; mute: boolean }[];
  canShareScreen: boolean;
  isSharingScreen: boolean;
  canUseCamera: boolean;
  isCameraOn: boolean;
}

export interface DiscordSound extends Named {
  guildId: string;
}

/** Core -> windows. The virtual deck does not receive `keyDown`, `keyUp`, `notice` and `plugins`. */
export type DeckEvent =
  | { type: 'state'; state: DeckState }
  | { type: 'keyDown' | 'keyUp'; pageId: string; position: Position }
  | { type: 'feedback'; keyId: string; outcome: Outcome; message: string }
  | { type: 'notice'; message: string }
  | { type: 'catalog'; actions: PluginAction[] }
  | { type: 'displays'; displays: Display[] }
  | { type: 'plugins'; plugins: PluginInfo[] }
  | { type: 'discord'; discord: DiscordState };

/** Virtual deck -> core. */
export type DeckInput =
  | { type: 'keyDown' | 'keyUp'; pageId: string; position: Position }
  | { type: 'showPage'; pageId: string };

export interface ServerInfo {
  lanEnabled: boolean;
  /** One per LAN address, empty while LAN access is off. */
  lanUrls: { url: string; qrCode: string }[];
}

/** Commands of `src-tauri/src/lib.rs`. They reject with a message for the user. */
export interface EditorApi {
  getState(): Promise<DeckState>;
  dispatch(command: Command): Promise<void>;
  getPresentation(): Promise<Presentation>;
  /** Address of the settings page of a plugin key, or null. */
  openInspector(keyId: string): Promise<string | null>;
  reloadPlugins(): Promise<void>;
  /** Returns the name of the plugin, or null when cancelled. */
  installPlugin(): Promise<string | null>;
  openPluginsFolder(): Promise<void>;
  testKey(pageId: string, position: Position): Promise<string>;
  getDiscord(): Promise<DiscordState>;
  configureDiscord(clientId: string): Promise<void>;
  loginDiscord(): Promise<void>;
  logoutDiscord(): Promise<void>;
  discordServers(): Promise<Named[]>;
  /** Voice channels of a server. */
  discordChannels(guildId: string): Promise<Named[]>;
  discordSounds(): Promise<DiscordSound[]>;
  screenCount(): Promise<number>;
  openDiscordPortal(): Promise<string>;
  pickImage(): Promise<string | null>;
  pickProgram(): Promise<string | null>;
  getServerInfo(): Promise<ServerInfo>;
  setLanEnabled(enabled: boolean): Promise<ServerInfo>;
  openVirtualDeck(): Promise<void>;
  openConfigFolder(): Promise<void>;
  onEvent(listener: (event: DeckEvent) => void): () => void;
}
