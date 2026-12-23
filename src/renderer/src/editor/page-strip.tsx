import { ChevronRight, Plus, Trash2 } from 'lucide-react';
import { useState } from 'react';
import { pagePath, type Grid, type Page } from '@shared/model';
import { DeckPanel, KeyGrid } from '../components/deck-panel';
import { KeyFace } from '../components/key-face';
import { editorImageUrl, type Dispatch } from './api';
import { ConfirmDialog } from './confirm-dialog';
import { EditableName } from './editable-name';

interface Props {
  pages: Page[];
  grid: Grid;
  active: Page;
  dispatch: Dispatch;
}

/** Every page in small, in order. The open folders follow the page that holds them. */
export function PageStrip({ pages, grid, active, dispatch }: Props) {
  const [renaming, setRenaming] = useState<string | null>(null);
  const [confirming, setConfirming] = useState<Page | null>(null);
  const roots = pages.filter((page) => page.parentId === null);
  const [root, ...folders] = pagePath(pages, active);

  const remove = (page: Page) => {
    if (Object.keys(page.keys).length > 0) setConfirming(page);
    else dispatch({ type: 'page.delete', pageId: page.id });
  };

  const thumbnail = (page: Page) => (
    <div key={page.id} className="flex w-32 shrink-0 flex-col items-center gap-1.5">
      <button
        aria-label={page.name}
        aria-current={page.id === active.id ? 'page' : undefined}
        title="Double-clic pour renommer"
        onClick={() => dispatch({ type: 'page.activate', pageId: page.id })}
        onDoubleClick={() => setRenaming(page.id)}
        className="page-thumbnail"
      >
        <span inert className="block size-full">
          <DeckPanel rail={null}>
            <div className="deck-page">
              <KeyGrid page={page} pages={pages} grid={grid}>
                {(position, keyData, style, size) =>
                  keyData ? (
                    <span key={position} style={style}><KeyFace keyData={keyData} size={size} imageUrl={editorImageUrl} /></span>
                  ) : (
                    <span key={position} className="slot" style={style} />
                  )
                }
              </KeyGrid>
            </div>
          </DeckPanel>
        </span>
      </button>
      {renaming === page.id ? (
        <EditableName
          value={page.name}
          label="Nom de la page"
          onCancel={() => setRenaming(null)}
          onSubmit={(name) => {
            dispatch({ type: 'page.rename', pageId: page.id, name });
            setRenaming(null);
          }}
        />
      ) : (
        <span className={`max-w-full truncate text-[13px] font-medium ${page.id === active.id ? 'text-ink' : 'text-muted'}`}>{page.name}</span>
      )}
    </div>
  );

  return (
    <nav aria-label="Pages" className="flex items-center gap-3 overflow-x-auto bg-panel px-4 pt-3 pb-2 shadow-[0_-1px_0_rgb(35_38_42/0.14)]">
      {roots.map((page) => [
        thumbnail(page),
        ...(page === root
          ? folders.flatMap((folder) => [
              <ChevronRight key={`${folder.id}-arrow`} size={18} className="shrink-0 text-muted" />,
              thumbnail(folder),
            ])
          : []),
      ])}
      <button className="control flex shrink-0 items-center gap-1.5" aria-label="Ajouter une page" onClick={() => dispatch({ type: 'page.create' })}>
        <Plus size={16} /> Page
      </button>
      {folders.length === 0 && (
        <button
          className="icon-button ml-auto"
          aria-label="Supprimer la page"
          title="Supprimer la page"
          disabled={roots.length < 2}
          onClick={() => remove(active)}
        >
          <Trash2 size={17} />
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
