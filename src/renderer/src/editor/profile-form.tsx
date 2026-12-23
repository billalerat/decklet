import { X } from 'lucide-react';
import { useEffect, useState } from 'react';
import type { AppRule, Profile } from '@shared/model';
import type { Named } from '@shared/protocol';
import { api, errorMessage, type Dispatch } from './api';
import { Choice } from './form';

interface Props {
  profile: Profile;
  /** False when the user turned automatic changes off. */
  isActive: boolean;
  dispatch: Dispatch;
  onError: (message: string) => void;
}

const fileName = (path: string) => path.split(/[\\/]/).at(-1) ?? path;

/** The programs that bring up this profile. */
export function ProfileForm({ profile, isActive, dispatch, onError }: Props) {
  const [open, setOpen] = useState<Named[] | null>(null);
  const rules = profile.apps ?? [];
  const pages = profile.pages.filter((page) => page.parentId === null);
  useEffect(() => {
    api.getApplications().then(setOpen, (reason: unknown) => onError(errorMessage(reason)));
  }, [onError]);

  const set = (apps: AppRule[]) => dispatch({ type: 'profile.setApps', apps });
  const add = (app: string, name: string) => {
    if (rules.some((rule) => rule.app.toLowerCase() === app.toLowerCase())) return;
    set([...rules, { app, name, whileOpen: false }]);
  };
  const pick = () =>
    api.pickProgram().then(
      (path) => path && add(fileName(path), fileName(path).replace(/\.exe$/i, '')),
      (reason: unknown) => onError(errorMessage(reason)),
    );

  return (
    <fieldset className="flex min-w-0 flex-col gap-2.5">
      <legend className="field-label mb-1.5">Afficher le profil « {profile.name} » avec</legend>
      {rules.map((rule, index) => (
        <div key={rule.app} className="flex flex-col gap-2 rounded-lg bg-ground/45 p-2">
          <div className="flex items-center gap-1 pl-1.5">
            <span className="min-w-0 flex-1 truncate font-medium" title={rule.app}>{rule.name || rule.app}</span>
            <button type="button" className="icon-button" aria-label={`Enlever ${rule.name || rule.app}`} title="Enlever" onClick={() => set(rules.toSpliced(index, 1))}>
              <X size={15} />
            </button>
          </div>
          <Choice
            label={`Quand afficher le profil pour ${rule.name || rule.app}`}
            value={rule.whileOpen ? 'open' : 'front'}
            options={[['front', 'Au premier plan'], ['open', 'Tant qu’elle est ouverte']]}
            onChange={(value) => set(rules.with(index, { ...rule, whileOpen: value === 'open' }))}
          />
          {pages.length > 1 && (
            <select
              aria-label={`Page à montrer avec ${rule.name || rule.app}`}
              className="control"
              value={pages.some(({ id }) => id === rule.pageId) ? rule.pageId : ''}
              onChange={(event) => {
                const { pageId: _, ...rest } = rule;
                set(rules.with(index, event.target.value ? { ...rest, pageId: event.target.value } : rest));
              }}
            >
              <option value="">Dernière page utilisée</option>
              {pages.map(({ id, name }) => <option key={id} value={id}>{name}</option>)}
            </select>
          )}
        </div>
      ))}
      <select
        aria-label="Ajouter une application"
        className="control font-medium"
        value=""
        onChange={(event) => {
          const app = event.target.value;
          if (app === 'pick') void pick();
          else if (app) add(app, open?.find(({ id }) => id === app)?.name ?? app);
        }}
      >
        <option value="">Ajouter un jeu ou une application…</option>
        <option value="pick">Choisir un fichier .exe…</option>
        <optgroup label="Ouvertes en ce moment">
          {open?.map(({ id, name }) => <option key={id} value={id}>{name}</option>)}
        </optgroup>
      </select>
      <p className="text-xs leading-relaxed text-muted">
        {isActive
          ? 'Le deck change tout seul, puis revient au profil d’avant. Rien ne bouge pendant que tu es dans cette fenêtre.'
          : 'Le changement automatique est coupé dans les Réglages.'}
      </p>
    </fieldset>
  );
}
