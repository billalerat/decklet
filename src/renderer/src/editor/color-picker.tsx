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

interface Props {
  value: string;
  /** Colour of the logo on the key. */
  brand: string | null;
  onChange: (value: string) => void;
}

export function ColorPicker({ value, brand, onChange }: Props) {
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
      {brand && brand !== value && (
        <button type="button" className="control mt-3 flex items-center gap-2" onClick={() => onChange(brand)}>
          <span className="size-4 rounded-full shadow-[inset_0_0_0_1px_rgb(0_0_0/0.2)]" style={{ background: brand }} />
          Prendre la couleur du logo
        </button>
      )}
    </fieldset>
  );
}
