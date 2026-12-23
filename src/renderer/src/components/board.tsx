import { Activity, ArrowDown, ArrowUp, MemoryStick, Zap } from 'lucide-react';
import type { Board, Chip } from '@shared/protocol';
import { Graph } from './widgets';

/** The needle goes from one side to the other of its dial. */
const SWING = 50;
const angle = (value: number) => (value / 50 - 1) * SWING;
/** A point of the dial, whose needle turns around (100, 122). */
const point = (value: number, radius: number) => {
  const turn = (angle(value) * Math.PI) / 180;
  return [100 + radius * Math.sin(turn), 122 - radius * Math.cos(turn)] as const;
};
const arc = (from: number, to: number, radius: number) =>
  `M ${point(from, radius).join(' ')} A ${radius} ${radius} 0 0 1 ${point(to, radius).join(' ')}`;
const HOT = 85;
const FULL = 90;

/** The whole PC at a glance: two meters with a needle, bars and a small screen. */
export function BoardPanel({ board, isPressed }: { board: Board; isPressed: boolean }) {
  const { cpu, gpu, bars, traffic, uptime, needsHwinfo } = board;
  return (
    <span className="panel panel-board" data-pressed={isPressed}>
      <span className="board">
        <ChipCard label="CPU" chip={cpu} hint={needsHwinfo ? 'avec HWiNFO' : ''} />
        <ChipCard label="GPU" chip={gpu} />
        <span className="board-card board-bars">
          {bars.map(({ name, value, text }) => (
            <span key={name} data-full={(value ?? 0) >= FULL}>
              <span>{name} <em>{text}</em></span>
              <i><b style={{ transform: `scaleX(${(value ?? 0) / 100})` }} /></i>
            </span>
          ))}
        </span>
        <span className="board-card board-screen">
          <Graph values={traffic.history} />
          <span><ArrowDown size="1em" aria-label="Réception" /> {traffic.down}</span>
          <span><ArrowUp size="1em" aria-label="Envoi" /> {traffic.up}</span>
          {uptime && <span className="board-uptime">Allumé {uptime}</span>}
        </span>
      </span>
    </span>
  );
}

function ChipCard({ label, chip: { name, load, temperature, details }, hint = '' }: { label: string; chip: Chip; hint?: string }) {
  return (
    <span className="board-card board-chip">
      <span className="board-name"><strong>{label}</strong> <span>{name}</span></span>
      <Meter label={label} value={load} />
      <span className="board-values">
        <span className="board-heat" data-hot={(temperature ?? 0) >= HOT}>{temperature ?? '–'}<sup>°C</sup></span>
        <span className="board-details">
          {temperature === null && hint && <span className="board-hint">{hint}</span>}
          {details.map((text) => {
            const Icon = text.endsWith(' W') ? Zap : text.endsWith('Hz') ? Activity : MemoryStick;
            return <span key={text.replace(/[\d,]+/, '')}><Icon size="1em" aria-hidden /> {text}</span>;
          })}
        </span>
      </span>
    </span>
  );
}

/** The dial never changes. Only the needle moves, apart: the graphics card turns it without drawing the rest again. */
function Meter({ label, value }: { label: string; value: number | null }) {
  const text = value === null ? '–' : `${value} %`;
  return (
    <span className="meter" role="img" aria-label={`Charge ${label} : ${text}`}>
      {DIAL}
      <i className="meter-needle" style={{ transform: `rotate(${angle(Math.min(100, value ?? 0))}deg)` }} />
      <span className="meter-cover">{text}</span>
    </span>
  );
}

const DIAL = (
  <svg viewBox="0 0 200 116" aria-hidden>
    <path className="meter-arc" d={arc(0, 80, 84)} />
    <path className="meter-arc meter-red" d={arc(80, 100, 84)} />
    {Array.from({ length: 21 }, (_, index) => index * 5).map((mark) => {
      const [x1, y1] = point(mark, 84);
      const [x2, y2] = point(mark, mark % 20 === 0 ? 94 : 89);
      return <line key={mark} className={mark > 80 ? 'meter-mark meter-red' : 'meter-mark'} {...{ x1, y1, x2, y2 }} />;
    })}
    {[0, 20, 40, 60, 80, 100].map((mark) => {
      const [x, y] = point(mark, 101);
      return <text key={mark} className="meter-number" {...{ x, y }} transform={`rotate(${angle(mark)} ${x} ${y})`}>{mark}</text>;
    })}
  </svg>
);
