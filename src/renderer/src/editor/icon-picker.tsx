import { FolderPlus, ImagePlus, Search, X } from 'lucide-react';
import { useEffect, useRef, useState, type UIEvent } from 'react';
import type { Icon } from '@shared/model';
import type { FoundIcon, IconSource, IconSources } from '@shared/protocol';
import { InkImage } from '../components/ink-image';
import { api, errorMessage, libraryUrl } from './api';
import { Choice } from './form';

interface Props {
  icon: Icon;
  /** `color` is the one of the brand, for a logo. */
  onChange: (icon: Icon, color?: string | null) => void;
  onError: (message: string) => void;
}

const PAGE_SIZE = 90;
/** Load more when less than this remains below, in pixels. */
const NEAR_END = 400;
const SOURCES: [IconSource, string][] = [['all', 'Tout'], ['lines', 'Dessins'], ['logos', 'Logos'], ['packs', 'Mes packs']];

/** The library: free drawings and logos, and the packs of the user. */
export function IconPicker({ icon, onChange, onError }: Props) {
  const [text, setText] = useState('');
  const [source, setSource] = useState<IconSource>('all');
  const [pack, setPack] = useState('');
  const [sources, setSources] = useState<IconSources | null>(null);
  const [found, setFound] = useState<{ total: number; icons: FoundIcon[] } | null>(null);
  const [chosen, setChosen] = useState<string | null>(null);
  const request = useRef(0);
  const isLoading = useRef(false);
  const list = useRef<HTMLDivElement>(null);
  const report = (reason: unknown) => onError(errorMessage(reason));

  const query = (offset: number) => ({ text, source, offset, limit: PAGE_SIZE, ...(source === 'packs' && pack ? { pack } : {}) });

  useEffect(() => {
    // Only the answer to the last question counts.
    const current = ++request.current;
    isLoading.current = true;
    api.searchIcons(query(0)).then((result) => {
      if (current !== request.current) return;
      isLoading.current = false;
      setFound(result);
      list.current?.scrollTo({ top: 0 });
    }, report);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [text, source, pack, sources]);

  useEffect(() => {
    if (source === 'packs' && !sources) api.getIconSources().then(setSources, report);
  }, [source, sources]);

  const loadMore = ({ currentTarget }: UIEvent<HTMLDivElement>) => {
    const rest = currentTarget.scrollHeight - currentTarget.scrollTop - currentTarget.clientHeight;
    if (!found || isLoading.current || rest > NEAR_END || found.icons.length >= found.total) return;
    const current = request.current;
    isLoading.current = true;
    api.searchIcons(query(found.icons.length)).then(({ icons }) => {
      if (current !== request.current) return;
      isLoading.current = false;
      setFound({ total: found.total, icons: [...found.icons, ...icons] });
    }, report);
  };

  const use = (id: string) => {
    setChosen(id);
    api.useIcon(id).then(({ icon, color }) => onChange(icon, color), report);
  };
  const changeFolders = (change: Promise<IconSources>) => {
    setPack('');
    change.then(setSources, report);
  };

  return (
    <fieldset className="flex min-w-0 flex-col gap-2.5">
      <legend className="field-label mb-1.5">Icône</legend>
      <label className="relative block">
        <Search size={16} className="pointer-events-none absolute top-2.5 left-3 text-muted" />
        <input
          type="search"
          aria-label="Chercher une icône"
          placeholder="Chercher : micro, épée, Discord…"
          className="control w-full pl-9"
          value={text}
          onChange={(event) => setText(event.target.value)}
        />
      </label>
      <Choice label="Source des icônes" value={source} options={SOURCES} onChange={(value) => setSource(value as IconSource)} />

      {source === 'packs' && sources && sources.packs.length > 1 && (
        <select aria-label="Pack" className="control" value={pack} onChange={(event) => setPack(event.target.value)}>
          <option value="">Tous mes packs</option>
          {sources.packs.map(({ id, name, count }) => <option key={id} value={id}>{name} ({count})</option>)}
        </select>
      )}

      <div
        ref={list}
        role="group"
        aria-label="Icônes trouvées"
        className="icon-list"
        onScroll={loadMore}
      >
        {found?.icons.map((entry) => (
          <button
            key={entry.id}
            type="button"
            title={entry.pack ? `${entry.name} (${entry.pack})` : entry.name}
            aria-label={entry.name}
            aria-pressed={entry.id === chosen}
            className="icon-tile"
            onClick={() => use(entry.id)}
          >
            {entry.isInk ? <InkImage url={libraryUrl(entry.id)} /> : <img src={libraryUrl(entry.id)} alt="" loading="lazy" draggable={false} />}
          </button>
        ))}
        {found?.total === 0 && (
          <p className="col-span-full px-3 py-6 text-center text-sm leading-relaxed text-[#cfd2ce]">
            {source === 'packs' && !text
              ? 'Ajoute le dossier où sont tes packs : ils resteront à leur place.'
              : `Aucune icône pour « ${text} ». Essaie un autre mot.`}
          </p>
        )}
      </div>

      {source === 'packs' && (
        <div className="flex flex-col gap-1.5">
          {sources?.folders.map((folder) => (
            <div key={folder} className="flex items-center gap-1 rounded-lg bg-raised pl-3 text-[13px]">
              <span className="min-w-0 flex-1 truncate" title={folder}>{folder}</span>
              <button type="button" className="icon-button" aria-label={`Retirer ${folder}`} title="Retirer ce dossier" onClick={() => changeFolders(api.removeIconFolder(folder))}>
                <X size={15} />
              </button>
            </div>
          ))}
          <button type="button" className="control flex items-center justify-center gap-2" onClick={() => changeFolders(api.addIconFolder())}>
            <FolderPlus size={16} /> Ajouter un dossier d’icônes
          </button>
        </div>
      )}

      <div className="flex gap-2">
        <input
          aria-label="Emoji"
          placeholder="Emoji"
          maxLength={16}
          className="control w-24"
          value={icon.kind === 'emoji' ? icon.value : ''}
          onChange={(event) => {
            const value = event.target.value.trim();
            onChange(value ? { kind: 'emoji', value } : { kind: 'default' });
          }}
        />
        <button
          type="button"
          className="control flex flex-1 items-center justify-center gap-2"
          onClick={() => void api.pickImage().then((image) => image && onChange(image), report)}
        >
          <ImagePlus size={16} /> Image du PC
        </button>
        <button type="button" className="control" disabled={icon.kind === 'default'} onClick={() => onChange({ kind: 'default' })}>
          Enlever
        </button>
      </div>
    </fieldset>
  );
}
