import {
  Activity, AudioLines, CircleHelp, CornerUpLeft, FileStack, Folder, Globe, HeadphoneOff, Headphones, Keyboard, Layers, ListOrdered, Mic, MicOff,
  Music, Pause, Phone, PhoneOff, Play, Puzzle, Radio, RadioTower, Rocket, ScreenShare, SkipBack, SkipForward, SlidersHorizontal,
  SlidersVertical, Speaker, Timer, User, Video, Volume1, Volume2, VolumeX,
  type LucideIcon,
} from 'lucide-react';

/** The drawings of the built-in actions, under the names used by the core. */
const SYMBOLS: Record<string, LucideIcon> = {
  activity: Activity,
  'audio-lines': AudioLines,
  'corner-up-left': CornerUpLeft,
  'file-stack': FileStack,
  folder: Folder,
  globe: Globe,
  'headphone-off': HeadphoneOff,
  headphones: Headphones,
  keyboard: Keyboard,
  layers: Layers,
  'list-ordered': ListOrdered,
  mic: Mic,
  'mic-off': MicOff,
  music: Music,
  pause: Pause,
  phone: Phone,
  'phone-off': PhoneOff,
  play: Play,
  puzzle: Puzzle,
  radio: Radio,
  'radio-tower': RadioTower,
  rocket: Rocket,
  'screen-share': ScreenShare,
  'skip-back': SkipBack,
  'skip-forward': SkipForward,
  'sliders-horizontal': SlidersHorizontal,
  'sliders-vertical': SlidersVertical,
  speaker: Speaker,
  timer: Timer,
  user: User,
  video: Video,
  'volume-1': Volume1,
  'volume-2': Volume2,
  'volume-x': VolumeX,
};

/** Drawn as large as the text around it. */
export function Glyph({ name, strokeWidth = 1.75 }: { name: string; strokeWidth?: number }) {
  const Drawing = SYMBOLS[name] ?? CircleHelp;
  return <Drawing aria-hidden size="1em" strokeWidth={strokeWidth} />;
}
