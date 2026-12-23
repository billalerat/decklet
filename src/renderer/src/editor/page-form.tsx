import { useState } from 'react';
import type { DeckState, Page } from '@shared/model';
import type { Dispatch } from './api';
import { Field } from './form';
import { IconPicker } from './icon-picker';
import { ProfileForm } from './profile-form';

interface Props {
  state: DeckState;
  page: Page;
  isAutomatic: boolean;
  dispatch: Dispatch;
  onError: (message: string) => void;
}

/** Shown while no key is selected. */
export function PageForm({ state, page, isAutomatic, dispatch, onError }: Props) {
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
      {page.parentId !== null && (
        <label className="flex items-center gap-3">
          <input
            type="checkbox"
            className="size-4 accent-accent"
            checked={page.autoBack !== undefined}
            onChange={(event) => dispatch({ type: 'page.setAutoBack', pageId: page.id, seconds: event.target.checked ? 0 : null })}
          />
          Refermer ce dossier après un appui
        </label>
      )}
      {page.parentId === null && (
        <IconPicker
          icon={page.icon ?? { kind: 'default' }}
          onChange={(icon) => dispatch({ type: 'page.setIcon', pageId: page.id, icon: icon.kind === 'default' ? null : icon })}
          onError={onError}
        />
      )}
      <hr className="border-line" />
      <ProfileForm profile={state.profile} isActive={isAutomatic} dispatch={dispatch} onError={onError} />
    </div>
  );
}
