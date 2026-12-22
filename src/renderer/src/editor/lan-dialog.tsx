import { useEffect, useRef, useState } from 'react';
import type { ServerInfo } from '@shared/protocol';
import { api, errorMessage } from './api';

interface Props {
  onClose: () => void;
  onError: (message: string) => void;
}

export function LanDialog({ onClose, onError }: Props) {
  const ref = useRef<HTMLDialogElement>(null);
  const [info, setInfo] = useState<ServerInfo | null>(null);
  const [busy, setBusy] = useState(false);
  const [index, setIndex] = useState(0);

  useEffect(() => {
    const dialog = ref.current;
    dialog?.showModal();
    api.getServerInfo().then(setInfo, (reason: unknown) => onError(errorMessage(reason)));
    return () => dialog?.close();
  }, [onError]);

  const toggle = async (enabled: boolean) => {
    setBusy(true);
    try {
      setInfo(await api.setLanEnabled(enabled));
    } catch (reason) {
      onError(errorMessage(reason));
    } finally {
      setBusy(false);
    }
  };

  const address = info?.lanUrls[index] ?? info?.lanUrls[0];

  return (
    <dialog
      ref={ref}
      onCancel={onClose}
      className="m-auto w-[26rem] rounded-xl border border-line bg-panel p-5 text-ink shadow-2xl backdrop:bg-black/60"
    >
      <h2 className="text-base font-semibold">Téléphone ou tablette</h2>
      <label className="mt-3 flex cursor-pointer items-start gap-3">
        <input
          type="checkbox"
          className="mt-0.5 size-4 accent-accent"
          checked={info?.lanEnabled ?? false}
          disabled={!info || busy}
          onChange={(event) => void toggle(event.target.checked)}
        />
        <span>
          Autoriser l’accès depuis le réseau local
          <span className="mt-1 block text-xs leading-relaxed text-muted">
            Toute personne qui a ce lien peut appuyer sur tes touches. À activer sur un réseau de confiance uniquement.
          </span>
        </span>
      </label>

      {info?.lanEnabled && !address && <p className="mt-4 text-accent">Aucun réseau local détecté sur ce PC.</p>}
      {info?.lanEnabled && address && (
        <div className="mt-4 flex flex-col items-center gap-3">
          <img src={address.qrCode} alt="QR code du deck virtuel" className="size-52 rounded-lg" />
          {info.lanUrls.length > 1 && (
            <select aria-label="Adresse réseau" className="control" value={index} onChange={(event) => setIndex(Number(event.target.value))}>
              {info.lanUrls.map(({ url }, i) => <option key={url} value={i}>{new URL(url).host}</option>)}
            </select>
          )}
          <code className="w-full rounded-md bg-ground p-2 text-xs break-all text-muted select-text">{address.url}</code>
          <p className="text-xs leading-relaxed text-muted">
            Si la page ne s’ouvre pas, autorise Decklet dans le pare-feu, ou essaie une autre adresse.
          </p>
        </div>
      )}

      <div className="mt-5 flex justify-end">
        <button className="control" onClick={onClose}>Fermer</button>
      </div>
    </dialog>
  );
}
