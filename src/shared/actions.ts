/** Catalogue of built-in actions. The Rust side is in `src-tauri/src/actions/builtin.rs`. */
export interface ActionDefinition {
  id: string;
  name: string;
  category: string;
  /** Written on the key while it has no title of its own. */
  label: string;
  /** Name of a drawing of `components/glyph.tsx`. */
  symbol: string;
  background: string;
}

/** The two plastics of the keys, as in `builtin.rs`. */
export const BONE = '#d9d5c9';
export const GRAPHITE = '#24282a';

const SYSTEM = 'Système';
const SOUND = 'Son et musique';
const NAVIGATION = 'Navigation';
const DISCORD = 'Discord';

export const FOLDER_ACTION = 'decklet.nav.folder';
export const MIXER_ACTION = 'decklet.audio.mixer';
export const PLAYER_ACTION = 'decklet.media.player';

// One action per line: a Rust test compares this list with its own.
export const BUILTIN_ACTIONS: readonly ActionDefinition[] = [
  { id: 'decklet.system.run', name: 'Lancer une application', category: SYSTEM, label: 'Lancer', symbol: 'rocket', background: BONE },
  { id: 'decklet.system.openUrl', name: 'Ouvrir une URL', category: SYSTEM, label: 'Site web', symbol: 'globe', background: BONE },
  { id: 'decklet.system.keys', name: 'Raccourci / texte', category: SYSTEM, label: 'Raccourci', symbol: 'keyboard', background: BONE },
  { id: 'decklet.system.http', name: 'Requête HTTP', category: SYSTEM, label: 'Requête', symbol: 'radio-tower', background: BONE },
  { id: 'decklet.system.monitor', name: 'État du PC', category: SYSTEM, label: 'PC', symbol: 'activity', background: BONE },
  { id: 'decklet.audio.mixer', name: 'Curseurs de volume', category: SOUND, label: 'Volumes', symbol: 'sliders-vertical', background: GRAPHITE },
  { id: 'decklet.audio.volume', name: 'Volume', category: SOUND, label: 'Volume', symbol: 'volume-2', background: GRAPHITE },
  { id: 'decklet.audio.device', name: 'Sortie audio', category: SOUND, label: 'Sortie audio', symbol: 'speaker', background: GRAPHITE },
  { id: 'decklet.media.player', name: 'Musique en cours', category: SOUND, label: 'Musique', symbol: 'music', background: GRAPHITE },
  { id: 'decklet.media.control', name: 'Commande de musique', category: SOUND, label: 'Lecture', symbol: 'play', background: GRAPHITE },
  { id: 'decklet.flow.multi', name: 'Multi-action', category: SYSTEM, label: 'Multi', symbol: 'list-ordered', background: BONE },
  { id: 'decklet.time.timer', name: 'Minuteur', category: SYSTEM, label: 'Minuteur', symbol: 'timer', background: BONE },
  { id: 'decklet.nav.page', name: 'Changer de page', category: NAVIGATION, label: 'Page', symbol: 'file-stack', background: BONE },
  { id: 'decklet.nav.folder', name: 'Ouvrir un dossier', category: NAVIGATION, label: 'Dossier', symbol: 'folder', background: BONE },
  { id: 'decklet.nav.back', name: 'Retour', category: NAVIGATION, label: 'Retour', symbol: 'corner-up-left', background: BONE },
  { id: 'decklet.nav.profile', name: 'Changer de profil', category: NAVIGATION, label: 'Profil', symbol: 'layers', background: BONE },
  { id: 'decklet.discord.mute', name: 'Couper le micro', category: DISCORD, label: 'Micro', symbol: 'mic', background: GRAPHITE },
  { id: 'decklet.discord.deafen', name: 'Couper le son', category: DISCORD, label: 'Son', symbol: 'headphones', background: GRAPHITE },
  { id: 'decklet.discord.channel', name: 'Salon vocal', category: DISCORD, label: 'Salon', symbol: 'phone', background: GRAPHITE },
  { id: 'decklet.discord.volume', name: 'Volume Discord', category: DISCORD, label: 'Volume', symbol: 'volume-2', background: GRAPHITE },
  { id: 'decklet.discord.voiceMode', name: 'Mode de voix', category: DISCORD, label: 'Voix', symbol: 'audio-lines', background: GRAPHITE },
  { id: 'decklet.discord.device', name: 'Périphérique audio', category: DISCORD, label: 'Périphérique', symbol: 'sliders-horizontal', background: GRAPHITE },
  { id: 'decklet.discord.person', name: 'Volume d’une personne', category: DISCORD, label: 'Personne', symbol: 'user', background: GRAPHITE },
  { id: 'decklet.discord.screen', name: 'Partager l’écran', category: DISCORD, label: 'Écran', symbol: 'screen-share', background: GRAPHITE },
  { id: 'decklet.discord.camera', name: 'Caméra', category: DISCORD, label: 'Caméra', symbol: 'video', background: GRAPHITE },
  { id: 'decklet.discord.sound', name: 'Soundboard', category: DISCORD, label: 'Soundboard', symbol: 'music', background: GRAPHITE },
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
  symbol?: string;
  icon?: string | null;
  background: string;
}

export function listActions(pluginActions: readonly PluginAction[]): ListedAction[] {
  const listed = pluginActions.filter((action) => action.isListed);
  return [...BUILTIN_ACTIONS, ...listed.map((action) => ({ ...action, background: GRAPHITE }))];
}

/** Mirrors `can_be_a_step` in `builtin.rs`: the others need a key of their own. */
const NEED_A_KEY = new Set(['decklet.nav.folder', MIXER_ACTION, 'decklet.flow.multi', 'decklet.time.timer', 'decklet.system.monitor']);
export const STEP_ACTIONS = BUILTIN_ACTIONS.filter((action) => !NEED_A_KEY.has(action.id));

export const isDiscord = (id: string) => id.startsWith('decklet.discord.');

export const isBuiltin = (id: string) => BUILTIN_ACTIONS.some((action) => action.id === id);
