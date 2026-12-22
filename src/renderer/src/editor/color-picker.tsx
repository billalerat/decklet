import { Pipette } from 'lucide-react';
import { BONE, GRAPHITE } from '@shared/actions';

/** Plastics that go together on one deck. */
const COLORS: [value: string, name: string][] = [
  [GRAPHITE, 'Graphite'],
  [BONE, 'Ivoire'],
  ['#5c6468', 'Gris'],
  ['#2f5f8a', 'Bleu'],
  ['#2f6b46', 'Vert'],
  ['#d99a2b', 'Ambre'],
  ['#a8431f', 'Brique'],
  ['#6a4a78', 'Prune'],
];

export function ColorPicker({ value, onChange }: { value: string; onChange: (value: string) => void }) {
  const isCustom = !COLORS.some(([color]) => color === value);
  return (
    <fieldset className="min-w-0">
      <legend className="field-label mb-2">Couleur</legend>
      <div className="grid grid-cols-9 gap-2">
        {COLORS.map(([color, name]) => (
          <button
            key={color}
            type="button"
            title={name}
            aria-label={name}
            aria-pressed={color === value}
            className="color-swatch"
            style={{ '--cap': color }}
            onClick={() => onChange(color)}
          />
        ))}
        <label
          title="Autre couleur"
          className="color-swatch relative grid place-items-center"
          data-chosen={isCustom}
          style={{ '--cap': isCustom ? value : '#f1efe8' }}
        >
          <Pipette size={15} className={isCustom ? 'text-white mix-blend-difference' : 'text-muted'} />
          <input
            type="color"
            aria-label="Couleur de fond"
            className="absolute inset-0 size-full cursor-pointer opacity-0"
            value={value}
            onChange={(event) => onChange(event.target.value)}
          />
        </label>
      </div>
    </fieldset>
  );
}
