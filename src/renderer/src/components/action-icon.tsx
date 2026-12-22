import type { ListedAction } from '@shared/actions';
import { Glyph } from './glyph';

/** Small picture of an action: a drawing for the built-in ones, an image for plugins. */
export function ActionIcon({ action, className }: { action: ListedAction; className: string }) {
  return (
    <span className={`chip grid shrink-0 place-items-center overflow-hidden ${className}`}>
      {action.icon ? (
        <img src={action.icon} alt="" draggable={false} className="size-2/3 object-contain" />
      ) : (
        <Glyph name={action.symbol ?? 'puzzle'} />
      )}
    </span>
  );
}
