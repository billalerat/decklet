import { Check, TriangleAlert } from 'lucide-react';
import { BUILTIN_ACTIONS } from '@shared/actions';
import type { Grid, Key } from '@shared/model';
import type { Outcome } from '@shared/protocol';
import { BoardPanel } from './board';
import { Glyph } from './glyph';
import { InkImage } from './ink-image';
import { useActionName, usePresentation } from './use-presentation';
import { MixerPanel, MonitorFace, PlayerPanel, TimerFace } from './widgets';

interface Props {
  keyData: Key;
  /** Cells covered on the grid. */
  size?: Grid;
  imageUrl: (file: string) => string;
  isPressed?: boolean;
  /** Result of the last press, shown for a moment. */
  outcome?: Outcome | undefined;
}

const ONE_CELL: Grid = { columns: 1, rows: 1 };

/** A moulded key: its lamp, its drawing and its text. Shared by the editor and the virtual deck. */
export function KeyFace({ keyData, size = ONE_CELL, imageUrl, isPressed = false, outcome }: Props) {
  const { displays, actions } = usePresentation();
  const { icon, background, actionId } = keyData;
  const display = displays.get(keyData.id);
  const builtin = BUILTIN_ACTIONS.find((action) => action.id === actionId);
  const pluginAction = actions.find((action) => action.id === actionId);

  // What the user chose comes first, then what the action says, then its defaults.
  const image = icon.kind === 'image' ? (icon.style === 'tile' ? imageUrl(icon.file) : null) : icon.kind === 'default' ? display?.image : null;
  const shown = display?.showTitle || builtin ? display?.title : '';
  const title = keyData.title || shown || (icon.kind === 'image' ? '' : (builtin?.label ?? ''));
  const isDimmed = display?.isDimmed ?? false;
  const light = display?.light ?? 'off';
  const props = {
    className: 'cap',
    'data-pressed': isPressed,
    'data-light': light,
    'data-tone': isPale(background) ? 'pale' : 'dark',
    'data-dimmed': isDimmed,
    style: { '--cap': background },
  };

  const widget = display?.widget;
  if (widget?.kind === 'mixer') return <MixerPanel channels={widget.channels} size={size} />;
  if (widget?.kind === 'board') return <BoardPanel board={widget} isPressed={isPressed} />;
  if (widget?.kind === 'player') return <PlayerPanel player={widget} size={size} isPressed={isPressed} outcome={outcome} />;
  if (widget?.kind === 'timer') {
    return (
      <span {...props} data-light={widget.phase === 'running' ? 'on' : 'off'} data-ringing={widget.phase === 'ringing'}>
        <TimerFace timer={widget} title={keyData.title} />
      </span>
    );
  }
  if (widget?.kind === 'monitor') {
    return (
      <span {...props}>
        <MonitorFace gauges={widget.gauges} history={widget.history} title={keyData.title} />
      </span>
    );
  }

  // Pictures are little screens set in the key, with the text over them like on a real deck.
  if (image) {
    return (
      <span {...props}>
        {light !== 'off' && <span className="cap-lamp cap-lamp-over" />}
        <span className="cap-screen">
          <img src={image} alt="" draggable={false} className="size-full object-cover" />
          {title && (
            <span data-title data-place={display?.titleAlignment ?? 'bottom'} data-short={title.length <= 4} className="cap-screen-title" style={{ color: display?.titleColor || '#fff' }}>
              {title}
            </span>
          )}
          {outcome && (
            <span data-outcome={outcome} className="cap-screen-outcome">
              {outcome === 'ok' ? <Check size="1em" strokeWidth={3} /> : <TriangleAlert size="1em" strokeWidth={2.5} />}
            </span>
          )}
        </span>
      </span>
    );
  }

  return (
    <span {...props}>
      <span className="cap-lamp" data-outcome={outcome} />
      {/* A short text without a drawing, such as a counter, is the subject of the key. */}
      {!builtin && title && title.length <= 4 && icon.kind === 'default' ? (
        <span data-title className="cap-value">{title}</span>
      ) : (
        <>
          <span className="cap-drawing">
            {outcome === 'alert' ? (
              <TriangleAlert size="1em" strokeWidth={1.75} />
            ) : icon.kind === 'emoji' ? (
              <span className="cap-emoji">{icon.value}</span>
            ) : icon.kind === 'image' && icon.style === 'ink' ? (
              <InkImage url={imageUrl(icon.file)} isLine={icon.file.endsWith('.svg')} />
            ) : icon.kind === 'image' ? (
              <img src={imageUrl(icon.file)} alt="" draggable={false} className="cap-cutout" />
            ) : pluginAction?.icon ? (
              <img src={pluginAction.icon} alt="" draggable={false} className="size-[1em] object-contain" />
            ) : (
              <Glyph name={display?.symbol ?? builtin?.symbol ?? (pluginAction ? 'puzzle' : '')} />
            )}
          </span>
          {(title || display?.status) && (
            <span className="cap-text">
              {title && <span data-title className="cap-title">{title}</span>}
              {display?.status && <span data-status className="cap-status">{display.status}</span>}
            </span>
          )}
        </>
      )}
    </span>
  );
}

/** Dark text reads better on this colour. */
export function isPale(color: string): boolean {
  const [red = 0, green = 0, blue = 0] = [1, 3, 5].map((start) => Number.parseInt(color.slice(start, start + 2), 16) || 0);
  return red * 0.299 + green * 0.587 + blue * 0.114 > 140;
}

export function useKeyLabel(): (keyData: Key) => string {
  const nameOf = useActionName();
  return (keyData) => {
    const action = nameOf(keyData.actionId) ?? 'Plugin absent';
    return keyData.title ? `${keyData.title} (${action})` : action;
  };
}
