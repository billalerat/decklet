import { Music, Pause, Play, SkipBack, SkipForward, VolumeX, type LucideIcon } from 'lucide-react';
import type { Grid } from '@shared/model';
import type { Channel, KeyButton, MediaCommand, Outcome, Widget } from '@shared/protocol';

/**
 * Keys that draw more than an icon. On the deck, `use-deck-gestures.ts` finds what a finger touches
 * by these attributes: `data-slider`, the number of a slider, and `data-button`, a `KeyButton`.
 */

/** Sliders like those of a mixing desk. */
export function MixerPanel({ channels, size }: { channels: Channel[]; size: Grid }) {
  const isFlat = size.rows === 1 && size.columns > 1 && channels.length === 1;
  const isNarrow = channels.length >= 3 * size.columns;
  return (
    <span className="panel panel-mixer" data-flat={isFlat} data-narrow={isNarrow}>
      {channels.map((channel, index) => (
        <span
          key={index}
          className="fader"
          data-available={channel.isAvailable}
          data-muted={channel.isMuted}
          style={{ '--volume': channel.volume }}
        >
          <span
            className="fader-track"
            data-slider={channel.isAvailable ? index : undefined}
            role="slider"
            aria-label={channel.name}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={Math.round(channel.volume * 100)}
          >
            <span className="fader-cap" />
          </span>
          <span className="fader-label" data-button={channel.isAvailable ? encode({ kind: 'mute', index }) : undefined}>
            <span className="fader-name">{channel.name}</span>
            <span className="fader-value">
              {channel.isMuted ? <><VolumeX size="1.1em" /> Coupé</> : channel.isAvailable ? `${channel.percent} %` : isNarrow ? '–' : 'Pas de son'}
            </span>
          </span>
        </span>
      ))}
    </span>
  );
}

const encode = (button: KeyButton) => JSON.stringify(button);

interface PlayerProps {
  player: Extract<Widget, { kind: 'player' }>;
  size: Grid;
  isPressed: boolean;
  outcome: Outcome | undefined;
}

/** A small screen with the music being played. A press anywhere plays or pauses. */
export function PlayerPanel({ player, size, isPressed, outcome }: PlayerProps) {
  const isWide = size.columns > 1;
  const shape = size.rows > 1 ? (isWide ? 'large' : 'column') : isWide ? 'wide' : 'square';
  const cover = player.cover ? (
    <img src={player.cover} alt="" draggable={false} className="player-cover" />
  ) : (
    <span className="player-cover player-blank"><Music size="1em" strokeWidth={1.5} /></span>
  );
  const hasAll = shape === 'large' || size.columns > 2;
  return (
    <span className="panel panel-player" data-shape={shape} data-pressed={isPressed} data-playing={player.isPlaying} data-outcome={outcome}>
      {cover}
      <span className="player-text">
        <span data-title className="player-title">{player.isAvailable ? player.title || 'Sans titre' : 'Aucune musique'}</span>
        <span className="player-artist">{player.artist}</span>
      </span>
      <span className="player-buttons">
        {hasAll && <PlayerButton command="previous" icon={SkipBack} label="Précédent" />}
        <PlayerButton command="toggle" icon={player.isPlaying ? Pause : Play} label={player.isPlaying ? 'Pause' : 'Lecture'} isMain />
        {hasAll && <PlayerButton command="next" icon={SkipForward} label="Suivant" />}
      </span>
    </span>
  );
}

interface PlayerButtonProps {
  command: MediaCommand;
  icon: LucideIcon;
  label: string;
  isMain?: boolean;
}

function PlayerButton({ command, icon: Icon, label, isMain = false }: PlayerButtonProps) {
  return (
    <span className="player-button" data-main={isMain} data-command={command} aria-label={label} role="img" data-button={encode({ kind: 'media', command })}>
      <Icon size="1em" strokeWidth={1.5} fill="currentColor" />
    </span>
  );
}

/** Time left, with a groove that empties. */
export function TimerFace({ timer, title }: { timer: Extract<Widget, { kind: 'timer' }>; title: string }) {
  const names = { idle: '', running: '', paused: 'En pause', ringing: 'Terminé' };
  return (
    <>
      <span className="cap-lamp" />
      <span className="timer-text" data-long={timer.text.length > 5}>{timer.text}</span>
      <span className="timer-groove"><span style={{ transform: `scaleX(${timer.progress})` }} /></span>
      <span className="cap-text"><span data-title className="cap-title">{names[timer.phase] || title || 'Minuteur'}</span></span>
    </>
  );
}

interface MonitorProps {
  gauges: { name: string; value: number | null; text: string }[];
  history: number[];
  title: string;
}

/** Several bars, or one large number over its last values. */
export function MonitorFace({ gauges, history, title }: MonitorProps) {
  const [only] = gauges;
  if (gauges.length === 1 && only) {
    return (
      <>
        <Graph values={history} />
        <span className="cap-lamp" />
        <span className="monitor-number" style={{ '--letters': only.text.length }}>{only.text}</span>
        <span className="cap-text"><span data-title className="cap-title">{title || only.name}</span></span>
      </>
    );
  }
  return (
    <>
      <span className="cap-lamp" />
      <span className="monitor-bars">
        {gauges.map(({ name, value, text }) => (
          <span key={name}>
            {name}
            <i><b style={{ transform: `scaleX(${(value ?? 0) / 100})` }} /></i>
            <em>{text}</em>
          </span>
        ))}
      </span>
      {title && <span className="cap-text"><span data-title className="cap-title">{title}</span></span>}
    </>
  );
}

/** The newest value is on the right. */
export function Graph({ values }: { values: number[] }) {
  if (values.length < 2) return null;
  const width = 40;
  const points = values.slice(-width - 1);
  const start = width - (points.length - 1);
  const line = points.map((value, index) => `${start + index},${(100 - value).toFixed(0)}`).join(' ');
  return (
    <svg className="monitor-graph" viewBox={`0 0 ${width} 100`} preserveAspectRatio="none" aria-hidden>
      <polygon points={`${start},100 ${line} ${width},100`} />
    </svg>
  );
}
