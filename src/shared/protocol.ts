import type { PluginAction } from './actions';
import type { Command, DeckState, Icon, ImageIcon, Position } from './model';

export type Outcome = 'ok' | 'alert';

export interface Channel {
  name: string;
  /** Place of the slider, from 0 to 1. */
  volume: number;
  /** What to write: Discord amplifies people up to 200 %. */
  percent: number;
  isMuted: boolean;
  /** False while the program is closed. */
  isAvailable: boolean;
}

/** Mirrors `Widget` in `src-tauri/src/model.rs`. */
export type Widget =
  | { kind: 'mixer'; channels: Channel[] }
  | { kind: 'player'; title: string; artist: string; cover: string | null; isPlaying: boolean; isAvailable: boolean }
  | { kind: 'timer'; text: string; progress: number; phase: 'idle' | 'running' | 'paused' | 'ringing' }
  | { kind: 'monitor'; gauges: Gauge[]; history: number[] }
  | ({ kind: 'board' } & Board);

export interface Gauge {
  name: string;
  /** From 0 to 100. Null for a sensor without an end, or without a value. */
  value: number | null;
  text: string;
}

/** The whole PC at a glance. */
export interface Board {
  cpu: Chip;
  gpu: Chip;
  bars: Gauge[];
  traffic: { down: string; up: string; history: number[] };
  uptime: string;
}

export interface Chip {
  name: string;
  load: number | null;
  temperature: number | null;
  details: string[];
}

export type MediaCommand = 'toggle' | 'next' | 'previous';

export type KeyButton = { kind: 'mute'; index: number } | { kind: 'media'; command: MediaCommand };

/** What an action shows on its key. The user's own title and icon come first. */
export interface Display {
  keyId: string;
  title: string;
  /** Second line of the built-in actions. */
  status: string;
  /** Name of a drawing of `components/glyph.tsx`. */
  symbol: string | null;
  light: 'off' | 'on' | 'alert';
  /** The state is unknown for now. */
  isDimmed: boolean;
  /** Drawn in place of everything else. */
  widget: Widget | null;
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
  /** Null: not wanted. */
  frames: FrameRate | null;
}

/** Images per second, under the clock of the deck. Null numbers: no game in front. */
export interface FrameRate {
  rate: number | null;
  /** Of the slowest hundredth of the images. */
  low: number | null;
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
  | { type: 'discord'; discord: DiscordState }
  | { type: 'frames'; frames: FrameRate | null };

/** Virtual deck -> core. */
export type DeckInput =
  | { type: 'keyDown' | 'keyUp'; pageId: string; position: Position }
  | { type: 'showPage'; pageId: string }
  | { type: 'showProfile'; profileId: string }
  | { type: 'slide'; pageId: string; position: Position; index: number; value: number }
  | { type: 'button'; pageId: string; position: Position; button: KeyButton };

export interface ServerInfo {
  lanEnabled: boolean;
  /** One per LAN address, empty while LAN access is off. */
  lanUrls: { url: string; qrCode: string }[];
}

export interface Screen {
  id: string;
  name: string;
  x: number;
  y: number;
  width: number;
  height: number;
  isPrimary: boolean;
  isTouch: boolean;
}

/** Mirrors `src-tauri/src/preferences.rs`. */
export interface Preferences {
  screens: Screen[];
  /** The screen the deck fills. Null: an ordinary window. */
  deckScreen: { id: string; name: string } | null;
  isDeckOpen: boolean;
  keepRunning: boolean;
  /** Shows the profile of the program being used. */
  autoProfile: boolean;
  /** Images per second, under the clock of the deck. */
  showsFrames: boolean;
  /** Null when this copy of Decklet cannot start with Windows. */
  startsWithWindows: boolean | null;
}

export type PreferenceChange =
  | { type: 'deckScreen'; value: string | null }
  | { type: 'keepRunning' | 'startsWithWindows' | 'autoProfile' | 'showsFrames'; value: boolean };

export type IconSource = 'all' | 'lines' | 'logos' | 'packs';

/** Mirrors `src-tauri/src/library`. */
export interface IconQuery {
  text: string;
  source: IconSource;
  /** Only the icons of this pack. */
  pack?: string;
  offset: number;
  limit: number;
}

export interface FoundIcon {
  id: string;
  name: string;
  isInk: boolean;
  pack: string | null;
}

export interface SensorChoices {
  sensors: { id: string; group: string; name: string; text: string }[];
  /** What HWiNFO shares: nothing, the sensors ticked for its gadget, or all of them. */
  hwinfo: 'none' | 'some' | 'all';
  /** Whether Decklet reads the temperature and the power of the processor by itself. */
  processor: 'ready' | 'old' | 'off' | 'noDriver' | 'unsupported';
}

/**
 * The device a key was set for. Windows gives a USB device another id and another number, such as
 * "(4- Fosi Audio C3)", when it changes socket or mode. Mirrors `find_device` in `pc/mod.rs`.
 */
export function findDevice(devices: readonly Named[], id: string, name: string): Named | undefined {
  const plain = (text: string) => text.replace(/ \(\d+- /, ' (');
  return devices.find((device) => device.id === id) ?? devices.find((device) => name && plain(device.name) === plain(name));
}

/** Mirrors `src-tauri/src/pc/commands.rs`. */
export interface SoundChoices {
  outputs: Named[];
  inputs: Named[];
  /** Programs that make sound now, by file name. */
  apps: Named[];
  /** Identifiers of the programs that play music now. */
  players: string[];
}

/** Mirrors `Report` in `src-tauri/src/imports.rs`. */
export interface ImportReport {
  /** Null for a single key. */
  profile: string | null;
  count: number;
  /** Names of the actions that Decklet does not have. */
  missing: string[];
}

export interface IconSources {
  packs: { id: string; name: string; count: number }[];
  folders: string[];
}

/** Commands of `src-tauri/src/lib.rs` and `preferences.rs`. They reject with a message for the user. */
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
  pickImage(): Promise<ImageIcon | null>;
  pickProgram(): Promise<string | null>;
  getServerInfo(): Promise<ServerInfo>;
  setLanEnabled(enabled: boolean): Promise<ServerInfo>;
  getPreferences(): Promise<Preferences>;
  changePreference(change: PreferenceChange): Promise<Preferences>;
  setDeckOpen(open: boolean): Promise<void>;
  /** Called when they change, from anywhere. */
  onPreferences(listener: (preferences: Preferences) => void): () => void;
  quit(): Promise<void>;
  searchIcons(query: IconQuery): Promise<{ total: number; icons: FoundIcon[] }>;
  getIconSources(): Promise<IconSources>;
  /** Copies the icon for a key. `color` is the one of the brand. */
  useIcon(id: string): Promise<{ icon: ImageIcon; color: string | null }>;
  addIconFolder(): Promise<IconSources>;
  removeIconFolder(folder: string): Promise<IconSources>;
  getProgramIcon(path: string): Promise<Icon>;
  getSoundChoices(): Promise<SoundChoices>;
  getSensors(): Promise<SensorChoices>;
  /** Windows asks the user first. */
  setProcessorAccess(enabled: boolean): Promise<void>;
  openDriverPage(): Promise<string>;
  /** Programs with a window: file name, and name. */
  getApplications(): Promise<Named[]>;
  getElgatoProfiles(): Promise<Named[]>;
  importElgatoProfile(id: string): Promise<ImportReport>;
  /** Null when cancelled. A single key goes to `position`. */
  importFile(pageId: string, position: Position | null): Promise<ImportReport | null>;
  openConfigFolder(): Promise<void>;
  onEvent(listener: (event: DeckEvent) => void): () => void;
}
