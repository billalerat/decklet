/** Catalogue of built-in actions. The Rust side is in `src-tauri/src/actions/builtin.rs`. */
export interface ActionDefinition {
  id: string;
  name: string;
  category: string;
  emoji: string;
  background: string;
}

const SYSTEM = 'Système';
const NAVIGATION = 'Navigation';
const DISCORD = 'Discord';

export const FOLDER_ACTION = 'decklet.nav.folder';

// One action per line: a Rust test compares this list with its own.
export const BUILTIN_ACTIONS: readonly ActionDefinition[] = [
  { id: 'decklet.system.run', name: 'Lancer une application', category: SYSTEM, emoji: '🚀', background: '#1e3a5f' },
  { id: 'decklet.system.openUrl', name: 'Ouvrir une URL', category: SYSTEM, emoji: '🌐', background: '#14532d' },
  { id: 'decklet.system.keys', name: 'Raccourci / texte', category: SYSTEM, emoji: '⌨️', background: '#3f3f46' },
  { id: 'decklet.system.http', name: 'Requête HTTP', category: SYSTEM, emoji: '📡', background: '#581c87' },
  { id: 'decklet.nav.page', name: 'Changer de page', category: NAVIGATION, emoji: '📄', background: '#7c2d12' },
  { id: 'decklet.nav.folder', name: 'Ouvrir un dossier', category: NAVIGATION, emoji: '📁', background: '#713f12' },
  { id: 'decklet.nav.back', name: 'Retour', category: NAVIGATION, emoji: '↩️', background: '#27272a' },
  { id: 'decklet.nav.profile', name: 'Changer de profil', category: NAVIGATION, emoji: '🗂️', background: '#134e4a' },
  { id: 'decklet.discord.mute', name: 'Couper le micro', category: DISCORD, emoji: '🎙️', background: '#2f3352' },
  { id: 'decklet.discord.deafen', name: 'Couper le son', category: DISCORD, emoji: '🎧', background: '#2f3352' },
  { id: 'decklet.discord.channel', name: 'Salon vocal', category: DISCORD, emoji: '📞', background: '#2f3352' },
  { id: 'decklet.discord.volume', name: 'Volume Discord', category: DISCORD, emoji: '🔊', background: '#2f3352' },
  { id: 'decklet.discord.voiceMode', name: 'Mode de voix', category: DISCORD, emoji: '📻', background: '#2f3352' },
  { id: 'decklet.discord.device', name: 'Périphérique audio', category: DISCORD, emoji: '🎚️', background: '#2f3352' },
  { id: 'decklet.discord.person', name: 'Volume d’une personne', category: DISCORD, emoji: '👤', background: '#2f3352' },
  { id: 'decklet.discord.screen', name: 'Partager l’écran', category: DISCORD, emoji: '🖥️', background: '#2f3352' },
  { id: 'decklet.discord.camera', name: 'Caméra', category: DISCORD, emoji: '📷', background: '#2f3352' },
  { id: 'decklet.discord.sound', name: 'Soundboard', category: DISCORD, emoji: '🎵', background: '#2f3352' },
];

/** Mirrors `PluginAction` in `src-tauri/src/model.rs`. Images are data URLs. */
export interface PluginAction {
  id: string;
  name: string;
  category: string;
  tooltip: string;
  icon: string | null;
  isListed: boolean;
  userTitleEnabled: boolean;
  hasInspector: boolean;
}

/** What an action list or a drag shows, wherever the action comes from. */
export interface ListedAction {
  id: string;
  name: string;
  category: string;
  tooltip?: string;
  emoji?: string;
  icon?: string | null;
  background: string;
}

const PLUGIN_BACKGROUND = '#25282c';

export function listActions(pluginActions: readonly PluginAction[]): ListedAction[] {
  const listed = pluginActions.filter((action) => action.isListed);
  return [...BUILTIN_ACTIONS, ...listed.map((action) => ({ ...action, background: PLUGIN_BACKGROUND }))];
}

export const isDiscord = (id: string) => id.startsWith('decklet.discord.');

export const isBuiltin = (id: string) => BUILTIN_ACTIONS.some((action) => action.id === id);
