import { Check, TriangleAlert } from 'lucide-react';
import { BUILTIN_ACTIONS } from '@shared/actions';
import type { Key } from '@shared/model';
import type { Outcome } from '@shared/protocol';
import { useActionName, usePresentation } from './use-presentation';

interface Props {
  keyData: Key;
  imageUrl: (file: string) => string;
  /** Result of the last press, shown for a moment. */
  outcome?: Outcome | undefined;
}

const TITLE_PLACE = {
  top: 'top-[6%]',
  middle: 'top-1/2 -translate-y-1/2',
  bottom: 'bottom-[6%]',
};

/** What the LCD of a key shows. Shared by the editor and the virtual deck. */
export function KeyFace({ keyData, imageUrl, outcome }: Props) {
  const { displays, actions } = usePresentation();
  const { icon, background, actionId } = keyData;
  const display = displays.get(keyData.id);

  // What the user chose comes first, then what the plugin sent, then the defaults of the action.
  const title = keyData.title || (display?.showTitle ? display.title : '');
  const alignment = display?.titleAlignment ?? 'bottom';
  const image = icon.kind === 'image' ? imageUrl(icon.file) : icon.kind === 'default' ? display?.image : null;
  const pluginAction = actions.find((action) => action.id === actionId);
  const actionIcon = pluginAction?.icon;
  const defaultEmoji = BUILTIN_ACTIONS.find((action) => action.id === actionId)?.emoji ?? (pluginAction ? '🧩' : '❔');
  const emoji = icon.kind === 'emoji' ? icon.value : defaultEmoji;

  return (
    <span className="key-face" style={{ background }}>
      {image ? (
        <img src={image} alt="" draggable={false} className="absolute inset-0 size-full object-cover" />
      ) : (
        <span
          className="absolute inset-x-0 grid place-items-center leading-none"
          style={{ fontSize: '42cqmin', top: 0, bottom: title && alignment === 'bottom' ? '22%' : 0 }}
        >
          {icon.kind === 'default' && actionIcon ? (
            <img src={actionIcon} alt="" draggable={false} className="size-[36cqmin] object-contain" />
          ) : (
            emoji
          )}
        </span>
      )}
      {title && (
        <span
          data-title
          className={`absolute inset-x-[5%] line-clamp-3 text-center font-semibold break-words whitespace-pre-line ${TITLE_PLACE[alignment]}`}
          style={{
            // A short text in the middle, such as a counter or a clock, is the subject of the key.
            fontSize: alignment === 'middle' && title.length <= 4 ? '30cqmin' : '15cqmin',
            lineHeight: 1.15,
            color: display?.titleColor ?? '#fff',
            textShadow: '0 1px 2px #000, 0 0 4px #000',
          }}
        >
          {title}
        </span>
      )}
      {outcome && (
        <span data-outcome={outcome} className="absolute inset-0 grid place-items-center bg-black/55">
          {outcome === 'ok' ? (
            <Check className="size-1/2 text-[#7ee2a8]" strokeWidth={3} />
          ) : (
            <TriangleAlert className="size-1/2 text-[#ffc53d]" strokeWidth={2.5} />
          )}
        </span>
      )}
    </span>
  );
}

export function useKeyLabel(): (keyData: Key) => string {
  const nameOf = useActionName();
  return (keyData) => {
    const action = nameOf(keyData.actionId) ?? 'Plugin absent';
    return keyData.title ? `${keyData.title} (${action})` : action;
  };
}
