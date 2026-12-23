import { FileDown } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import type { ImportReport, Named } from '@shared/protocol';
import { api, errorMessage } from './api';

interface Props {
  pageId: string;
  /** Selected cell, for a file with a single key. */
  position: string | null;
  onClose: () => void;
}

/** Brings in what was made with the official software. */
export function ImportDialog({ pageId, position, onClose }: Props) {
  const ref = useRef<HTMLDialogElement>(null);
  const [profiles, setProfiles] = useState<Named[]>([]);
  const [isBusy, setIsBusy] = useState(false);
  const [report, setReport] = useState<ImportReport | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const dialog = ref.current;
    dialog?.showModal();
    api.getElgatoProfiles().then(setProfiles, () => undefined);
    return () => dialog?.close();
  }, []);

  const run = async (work: () => Promise<ImportReport | null>) => {
    setIsBusy(true);
    setError(null);
    setReport(null);
    try {
      setReport(await work());
    } catch (reason) {
      setError(errorMessage(reason));
    } finally {
      setIsBusy(false);
    }
  };

  return (
    <dialog ref={ref} aria-label="Importer" onCancel={onClose} className="m-auto w-[30rem] rounded-xl border border-line bg-panel p-5 text-ink shadow-2xl backdrop:bg-black/60">
      <h2 className="text-base font-semibold">Importer du logiciel Elgato</h2>
      <p className="mt-1.5 leading-relaxed text-muted">
        Tes profils actuels ne changent pas : l’import crée un nouveau profil. Rien n’est modifié du côté d’Elgato.
      </p>

      {profiles.length > 0 && (
        <section className="mt-4">
          <h3 className="field-label mb-1.5">Trouvés sur ce PC</h3>
          <ul className="flex flex-col gap-1.5">
            {profiles.map(({ id, name }) => (
              <li key={id} className="flex items-center gap-2 rounded-lg bg-raised py-1 pr-1 pl-3">
                <span className="min-w-0 flex-1 truncate font-medium">{name}</span>
                <button className="control" disabled={isBusy} onClick={() => void run(() => api.importElgatoProfile(id))}>Importer</button>
              </li>
            ))}
          </ul>
        </section>
      )}

      <button className="control mt-4 flex items-center gap-2" disabled={isBusy} onClick={() => void run(() => api.importFile(pageId, position))}>
        <FileDown size={16} /> Choisir un fichier…
      </button>
      <p className="mt-2 text-xs leading-relaxed text-muted">
        Un profil (.streamDeckProfile) ou une seule touche (.streamDeckAction), placée dans la case sélectionnée.
      </p>

      {isBusy && <p role="status" className="mt-4">Import en cours…</p>}
      {error && <p role="alert" className="mt-4 text-danger">{error}</p>}
      {report && (
        <div role="status" className="mt-4 rounded-lg bg-raised p-3 leading-relaxed">
          <p className="font-medium">
            {report.profile ? `Profil « ${report.profile} » importé : ` : 'Touche importée : '}
            {report.count} {report.count > 1 ? 'touches' : 'touche'}.
          </p>
          {report.missing.length > 0 && (
            <p className="mt-1 text-muted">
              Sans équivalent dans Decklet : {report.missing.join(', ')}. Ces touches sont là, et marcheront si tu installes leur plugin.
            </p>
          )}
        </div>
      )}

      <div className="mt-5 flex justify-end">
        <button className="control" onClick={onClose}>Fermer</button>
      </div>
    </dialog>
  );
}
