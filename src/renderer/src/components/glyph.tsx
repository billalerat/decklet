import {
  AudioLines, CircleHelp, CornerUpLeft, FileStack, Folder, Globe, HeadphoneOff, Headphones, Keyboard, Layers, Mic, MicOff,
  Music, Phone, PhoneOff, Puzzle, Radio, RadioTower, Rocket, ScreenShare, SlidersHorizontal, User, Video, Volume2,
  type LucideIcon,
} from 'lucide-react';

/** The drawings of the built-in actions, under the names used by the core. */
const SYMBOLS: Record<string, LucideIcon> = {
  'audio-lines': AudioLines,
  'corner-up-left': CornerUpLeft,
  'file-stack': FileStack,
  folder: Folder,
  globe: Globe,
  'headphone-off': HeadphoneOff,
  headphones: Headphones,
  keyboard: Keyboard,
  layers: Layers,
  mic: Mic,
  'mic-off': MicOff,
  music: Music,
  phone: Phone,
  'phone-off': PhoneOff,
  puzzle: Puzzle,
  radio: Radio,
  'radio-tower': RadioTower,
  rocket: Rocket,
  'screen-share': ScreenShare,
  'sliders-horizontal': SlidersHorizontal,
  user: User,
  video: Video,
  'volume-2': Volume2,
};

/** Drawn as large as the text around it. */
export function Glyph({ name, strokeWidth = 1.75 }: { name: string; strokeWidth?: number }) {
  const Drawing = SYMBOLS[name] ?? CircleHelp;
  return <Drawing aria-hidden size="1em" strokeWidth={strokeWidth} />;
}
