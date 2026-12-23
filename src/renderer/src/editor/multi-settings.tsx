import { ArrowDown, ArrowUp, Plus, X } from 'lucide-react';
import { useState } from 'react';
import { STEP_ACTIONS } from '@shared/actions';
import type { ActionSettings } from '@shared/model';
import { Glyph } from '../components/glyph';
import { ActionSelect } from './action-select';
import { ActionForm, type ActionFormProps } from './action-settings';
import { Choice, Field } from './form';
import { describe, type Shortcut } from './shortcut-input';

/** Mirrors `Step` in `src-tauri/src/actions/multi.rs`. */
interface Step {
  actionId: string;
  settings: ActionSettings;
  /** Milliseconds before the next one. */
  wait: number;
}

interface Props extends ActionFormProps {
  set: (changes: ActionSettings) => void;
}

const MODES: [string, string][] = [['sequence', 'À la suite'], ['alternate', 'Une par appui'], ['random', 'Au hasard']];
const DEFAULT_WAIT = 100;

/** What tells one step from another of the same kind. */
function summary({ actionId, settings }: Step): string {
  const text = (name: string) => (typeof settings[name] === 'string' ? (settings[name] as string) : '');
  switch (actionId) {
    case 'decklet.system.keys':
      if (text('mode') === 'text') return text('text') && `« ${text('text')} »`;
      return settings['shortcut'] ? describe(settings['shortcut'] as Shortcut) : '';
    case 'decklet.system.run':
      return text('mode') === 'command' ? text('command') : (text('path').split(/[\\/]/).at(-1) ?? '');
    case 'decklet.system.openUrl':
      return text('url').replace(/^https?:\/\//, '');
    default:
      return '';
  }
}

/** Several actions on one key: a list, with the form of the open one. */
export function MultiSettings({ settings, set, ...rest }: Props) {
  const steps = (Array.isArray(settings['steps']) ? settings['steps'] : []) as Step[];
  // React needs a name for each step that follows it when it moves.
  const [names, setNames] = useState(() => steps.map(() => crypto.randomUUID()));
  const [open, setOpen] = useState<string | null>(null);
  const mode = typeof settings['mode'] === 'string' ? settings['mode'] : 'sequence';

  const change = (next: Step[], nextNames = names) => {
    setNames(nextNames);
    set({ steps: next });
  };
  const move = (index: number, offset: number) => {
    const target = index + offset;
    const swap = <T,>(list: T[]) => list.with(index, list[target] as T).with(target, list[index] as T);
    change(swap(steps), swap(names));
  };
  const add = (actionId: string) => {
    const name = crypto.randomUUID();
    change([...steps, { actionId, settings: {}, wait: DEFAULT_WAIT }], [...names, name]);
    setOpen(name);
  };

  return (
    <>
      <Choice label="Ordre" value={mode} options={MODES} onChange={(value) => set({ mode: value })} />
      <ol className="flex flex-col gap-2">
        {steps.map((step, index) => {
          const name = names[index] ?? String(index);
          const action = STEP_ACTIONS.find(({ id }) => id === step.actionId);
          const isOpen = open === name;
          return (
            <li key={name} className="rounded-lg bg-ground/45">
              <div className="flex items-center gap-0.5 p-1.5">
                <button
                  type="button"
                  aria-expanded={isOpen}
                  className="flex min-h-9 min-w-0 flex-1 items-center gap-2.5 rounded-md px-1.5 text-left font-medium hover:bg-raised/60"
                  onClick={() => setOpen(isOpen ? null : name)}
                >
                  <span className="chip grid size-7 shrink-0 place-items-center rounded-md text-[15px]"><Glyph name={action?.symbol ?? 'puzzle'} /></span>
                  <span className="min-w-0 truncate"><span className="tabular-nums">{index + 1}.</span> {summary(step) || (action?.name ?? step.actionId)}</span>
                </button>
                <button type="button" className="icon-button" aria-label={`Monter l’action ${index + 1}`} title="Monter" disabled={index === 0} onClick={() => move(index, -1)}>
                  <ArrowUp size={15} />
                </button>
                <button type="button" className="icon-button" aria-label={`Descendre l’action ${index + 1}`} title="Descendre" disabled={index === steps.length - 1} onClick={() => move(index, 1)}>
                  <ArrowDown size={15} />
                </button>
                <button type="button" className="icon-button" aria-label={`Enlever l’action ${index + 1}`} title="Enlever" onClick={() => change(steps.toSpliced(index, 1), names.toSpliced(index, 1))}>
                  <X size={15} />
                </button>
              </div>
              {isOpen && (
                <div className="flex flex-col gap-3 px-3 pt-1 pb-3">
                  {/* Without `onIcon`: a step has no key to give an icon to. */}
                  <ActionForm
                    state={rest.state}
                    discord={rest.discord}
                    dispatch={rest.dispatch}
                    onError={rest.onError}
                    actionId={step.actionId}
                    settings={step.settings}
                    onChange={(next) => change(steps.with(index, { ...step, settings: next }))}
                  />
                  {mode === 'sequence' && index < steps.length - 1 && (
                    <Field label="Attendre ensuite (millisecondes)">
                      <input
                        type="number"
                        min={0}
                        max={60000}
                        step={50}
                        className="control"
                        value={step.wait}
                        onChange={(event) => change(steps.with(index, { ...step, wait: Math.min(60_000, Math.max(0, event.target.valueAsNumber || 0)) }))}
                      />
                    </Field>
                  )}
                </div>
              )}
            </li>
          );
        })}
      </ol>
      <div className="relative">
        <Plus size={16} className="pointer-events-none absolute top-2.5 left-3" />
        <ActionSelect label="Ajouter une action" value="" empty="Ajouter une action…" className="w-full pl-9 font-medium" actions={STEP_ACTIONS} onChange={(actionId) => actionId && add(actionId)} />
      </div>
    </>
  );
}
