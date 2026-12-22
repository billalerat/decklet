import type { ListedAction } from '@shared/actions';

/** Small picture of an action: an emoji for the built-in ones, an image for plugins. */
export function ActionIcon({ action, className }: { action: ListedAction; className: string }) {
  return (
    <span className={`grid shrink-0 place-items-center overflow-hidden ${className}`} style={{ background: action.background }}>
      {action.icon ? <img src={action.icon} alt="" draggable={false} className="size-2/3 object-contain" /> : (action.emoji ?? '🧩')}
    </span>
  );
}
