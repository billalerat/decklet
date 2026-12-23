import type { ListedAction } from '@shared/actions';

interface Props {
  label: string;
  value: string;
  actions: readonly ListedAction[];
  /** Shown first, for "nothing". */
  empty?: string;
  /** Name of the current action when it is not in the list. */
  missing?: string;
  className?: string;
  onChange: (actionId: string) => void;
}

/** Actions by category. */
export function ActionSelect({ label, value, actions, empty, missing, className = '', onChange }: Props) {
  const categories = [...new Set(actions.map((action) => action.category))];
  return (
    <select aria-label={label} className={`control ${className}`} value={value} onChange={(event) => onChange(event.target.value)}>
      {empty !== undefined && <option value="">{empty}</option>}
      {value && !actions.some((action) => action.id === value) && <option value={value}>{missing ?? 'Plugin absent'}</option>}
      {categories.map((category) => (
        <optgroup key={category} label={category}>
          {actions.filter((action) => action.category === category).map(({ id, name }) => <option key={id} value={id}>{name}</option>)}
        </optgroup>
      ))}
    </select>
  );
}
