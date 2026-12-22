import { useState } from 'react';
import type { Page } from '@shared/model';
import type { Dispatch } from './api';
import { Field } from './form';
import { IconPicker } from './icon-picker';

/** Shown while no key is selected. */
export function PageForm({ page, dispatch, onError }: { page: Page; dispatch: Dispatch; onError: (message: string) => void }) {
  const [name, setName] = useState(page.name);
  return (
    <div className="flex flex-col gap-5">
      <p className="leading-relaxed text-muted">Sélectionne une touche pour la modifier. Ici, tu règles la page affichée.</p>
      <Field label="Nom de la page">
        <input
          className="control"
          maxLength={60}
          value={name}
          onChange={(event) => {
            setName(event.target.value);
            if (event.target.value.trim()) dispatch({ type: 'page.rename', pageId: page.id, name: event.target.value });
          }}
        />
      </Field>
      {page.parentId === null && (
        <IconPicker
          icon={page.icon ?? { kind: 'default' }}
          onChange={(icon) => dispatch({ type: 'page.setIcon', pageId: page.id, icon: icon.kind === 'default' ? null : icon })}
          onError={onError}
        />
      )}
    </div>
  );
}
