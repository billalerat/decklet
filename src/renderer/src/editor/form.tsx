import type { ReactNode } from 'react';

export function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <label className="flex flex-col gap-1.5">
      <span className="field-label">{label}</span>
      {children}
    </label>
  );
}

interface ChoiceProps {
  label: string;
  value: string;
  options: [value: string, name: string][];
  onChange: (value: string) => void;
}

export function Choice({ label, value, options, onChange }: ChoiceProps) {
  return (
    <div role="group" aria-label={label} className="flex rounded-lg bg-ground/70 p-[3px] shadow-[inset_0_1px_2px_rgb(35_38_42/0.2)]">
      {options.map(([option, name]) => (
        <button
          key={option}
          type="button"
          aria-pressed={option === value}
          className={`h-[30px] flex-1 rounded-[5px] px-2 font-medium ${option === value ? 'bg-raised text-ink shadow-[0_1px_2px_rgb(35_38_42/0.25)]' : 'text-muted hover:text-ink'}`}
          onClick={() => onChange(option)}
        >
          {name}
        </button>
      ))}
    </div>
  );
}
