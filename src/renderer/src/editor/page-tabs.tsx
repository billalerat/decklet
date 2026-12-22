import { ChevronRight, Plus, Trash2 } from 'lucide-react';
import { useState } from 'react';
import { pagePath, type Page } from '@shared/model';
import type { Dispatch } from './api';
import { ConfirmDialog } from './confirm-dialog';
import { EditableName } from './editable-name';

interface Props {
  pages: Page[];
  active: Page;
  dispatch: Dispatch;
}

export function PageTabs({ pages, active, dispatch }: Props) {
  const [renaming, setRenaming] = useState<string | null>(null);
  const [confirming, setConfirming] = useState<Page | null>(null);
  const roots = pages.filter((page) => page.parentId === null);
  const [root, ...folders] = pagePath(pages, active);

  const remove = (page: Page) => {
    if (Object.keys(page.keys).length > 0) setConfirming(page);
    else dispatch({ type: 'page.delete', pageId: page.id });
  };

  const tab = (page: Page, highlighted: boolean) =>
    renaming === page.id ? (
      <EditableName
        key={page.id}
        value={page.name}
        label="Nom de la page"
        onCancel={() => setRenaming(null)}
        onSubmit={(name) => {
          dispatch({ type: 'page.rename', pageId: page.id, name });
          setRenaming(null);
        }}
      />
    ) : (
      <button
        key={page.id}
        aria-current={page.id === active.id ? 'page' : undefined}
        title="Double-clic pour renommer"
        onClick={() => dispatch({ type: 'page.activate', pageId: page.id })}
        onDoubleClick={() => setRenaming(page.id)}
        className={`h-8 shrink-0 rounded-md px-3 ${highlighted ? 'bg-raised text-ink' : 'text-muted hover:text-ink'}`}
      >
        {page.name}
      </button>
    );

  return (
    <nav aria-label="Pages" className="flex items-center gap-1 overflow-x-auto border-t border-line px-4 py-2">
      {roots.map((page) => [
        tab(page, page.id === active.id),
        // The open folders follow the page that holds them.
        ...(page === root
          ? folders.flatMap((folder) => [
              <ChevronRight key={`${folder.id}-arrow`} size={14} className="shrink-0 text-muted" />,
              tab(folder, folder.id === active.id),
            ])
          : []),
      ])}
      <button className="icon-button" aria-label="Ajouter une page" title="Ajouter une page" onClick={() => dispatch({ type: 'page.create' })}>
        <Plus size={16} />
      </button>
      {folders.length === 0 && (
        <button
          className="icon-button ml-auto"
          aria-label="Supprimer la page"
          title="Supprimer la page"
          disabled={roots.length < 2}
          onClick={() => remove(active)}
        >
          <Trash2 size={16} />
        </button>
      )}
      {confirming && (
        <ConfirmDialog
          title={`Supprimer « ${confirming.name} » ?`}
          detail="Ses touches et ses dossiers seront supprimés définitivement."
          confirmLabel="Supprimer la page"
          onConfirm={() => dispatch({ type: 'page.delete', pageId: confirming.id })}
          onClose={() => setConfirming(null)}
        />
      )}
    </nav>
  );
}
