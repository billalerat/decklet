import { FolderOpen, PackagePlus, RefreshCw } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import type { PluginInfo } from '@shared/protocol';
import { usePresentation } from '../components/use-presentation';
import { api, errorMessage } from './api';

interface Props {
  onClose: () => void;
}

const STATUS: Record<PluginInfo['status'], { label: string; color: string }> = {
  starting: { label: 'Démarrage…', color: 'text-muted' },
  running: { label: 'En marche', color: 'text-accent font-medium' },
  failing: { label: 'En difficulté', color: 'text-accent' },
  stopped: { label: 'Arrêté', color: 'text-danger' },
};

export function PluginsDialog({ onClose }: Props) {
  const ref = useRef<HTMLDialogElement>(null);
  const { plugins } = usePresentation();
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<{ text: string; isError: boolean } | null>(null);

  useEffect(() => {
    const dialog = ref.current;
    dialog?.showModal();
    return () => dialog?.close();
  }, []);

  const run = async (task: () => Promise<string | null>) => {
    setBusy(true);
    setMessage(null);
    try {
      const text = await task();
      if (text) setMessage({ text, isError: false });
    } catch (reason) {
      setMessage({ text: errorMessage(reason), isError: true });
    } finally {
      setBusy(false);
    }
  };

  const install = async () => {
    const name = await api.installPlugin();
    return name && `« ${name} » est installé.`;
  };
  const reload = async () => {
    await api.reloadPlugins();
    return null;
  };
  const openFolder = async () => {
    await api.openPluginsFolder();
    return null;
  };

  return (
    <dialog
      ref={ref}
      onCancel={onClose}
      aria-label="Plugins"
      className="m-auto w-[34rem] rounded-xl border border-line bg-panel p-5 text-ink shadow-2xl backdrop:bg-black/60"
    >
      <div className="flex items-center gap-1">
        <h2 className="mr-auto text-base font-semibold">Plugins</h2>
        <button className="icon-button" aria-label="Relancer les plugins" title="Relancer les plugins" disabled={busy} onClick={() => void run(reload)}>
          <RefreshCw size={16} className={busy ? 'animate-spin' : ''} />
        </button>
        <button className="icon-button" aria-label="Ouvrir le dossier des plugins" title="Ouvrir le dossier des plugins" onClick={() => void run(openFolder)}>
          <FolderOpen size={16} />
        </button>
      </div>

      {plugins.length === 0 ? (
        <p className="my-6 text-center text-muted">Aucun plugin installé.</p>
      ) : (
        <ul className="my-3 max-h-80 divide-y divide-line overflow-y-auto">
          {plugins.map((plugin) => (
            <li key={`${plugin.id}/${plugin.status}`} className="flex items-start gap-3 py-2.5">
              <div className="min-w-0 flex-1">
                <p className="truncate">{plugin.name}</p>
                <p className="truncate text-xs text-muted">
                  {[plugin.author, plugin.version].filter(Boolean).join(', ') || plugin.id}
                </p>
                {plugin.message && <p className="mt-1 text-xs leading-relaxed text-muted select-text">{plugin.message}</p>}
              </div>
              <span className={`shrink-0 text-xs ${STATUS[plugin.status].color}`}>{STATUS[plugin.status].label}</span>
            </li>
          ))}
        </ul>
      )}

      {message && (
        <p role="status" className={`mb-3 text-xs ${message.isError ? 'text-danger' : 'text-ink'}`}>{message.text}</p>
      )}
      <p className="text-xs leading-relaxed text-muted">
        Un plugin a les mêmes droits que tes autres programmes : n’installe que ceux dont tu connais l’auteur. Les
        plugins protégés du Marketplace Elgato ne marchent que dans son logiciel.
      </p>
      <div className="mt-4 flex justify-end gap-2">
        <button className="control flex items-center gap-2" disabled={busy} onClick={() => void run(install)}>
          <PackagePlus size={15} /> Installer un plugin
        </button>
        <button className="control" onClick={onClose}>Fermer</button>
      </div>
    </dialog>
  );
}
