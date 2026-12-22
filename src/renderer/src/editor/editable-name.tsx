import { useState } from 'react';

interface Props {
  value: string;
  label: string;
  onSubmit: (name: string) => void;
  onCancel: () => void;
}

/** Small text field for names: Enter or leaving the field saves, Escape cancels. */
export function EditableName({ value, label, onSubmit, onCancel }: Props) {
  const [draft, setDraft] = useState(value);
  const submit = () => {
    const name = draft.trim();
    if (name && name !== value) onSubmit(name);
    else onCancel();
  };
  return (
    <input
      autoFocus
      aria-label={label}
      className="control w-40"
      maxLength={60}
      value={draft}
      onFocus={(event) => event.target.select()}
      onChange={(event) => setDraft(event.target.value)}
      onBlur={submit}
      onKeyDown={(event) => {
        if (event.key === 'Enter') event.currentTarget.blur();
        if (event.key === 'Escape') onCancel();
      }}
    />
  );
}
