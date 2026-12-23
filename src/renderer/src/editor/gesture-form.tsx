import { STEP_ACTIONS } from '@shared/actions';
import type { Gesture, Key } from '@shared/model';
import { ActionSelect } from './action-select';
import { ActionForm, type ActionFormProps } from './action-settings';

interface Props extends Pick<ActionFormProps, 'state' | 'discord' | 'dispatch' | 'onError'> {
  pageId: string;
  position: string;
  keyData: Key;
  gesture: Gesture;
}

const HINTS: Record<Gesture, string> = {
  double: 'Avec un double appui, l’appui simple attend un court instant pour savoir si un second arrive.',
  long: 'Garde le doigt posé un peu moins d’une demi-seconde. L’appui simple agit alors quand tu lèves le doigt.',
};

/** What a double or a long press on the key does. */
export function GestureForm({ pageId, position, keyData, gesture, dispatch, ...rest }: Props) {
  const action = keyData[gesture];
  return (
    <>
      <ActionSelect
        label={gesture === 'double' ? 'Action du double appui' : 'Action de l’appui long'}
        value={action?.actionId ?? ''}
        empty="Rien"
        actions={STEP_ACTIONS}
        onChange={(actionId) => dispatch({ type: 'key.setGesture', pageId, position, gesture, action: actionId ? { actionId, settings: {} } : null })}
      />
      {action && (
        <ActionForm
          key={action.actionId}
          {...rest}
          dispatch={dispatch}
          actionId={action.actionId}
          settings={action.settings}
          onChange={(settings) => dispatch({ type: 'key.setGesture', pageId, position, gesture, action: { ...action, settings } })}
        />
      )}
      <p className="text-xs leading-relaxed text-muted">{HINTS[gesture]}</p>
    </>
  );
}
