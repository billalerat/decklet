import { ExternalLink } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import type { DiscordState } from '@shared/protocol';
import { api, errorMessage } from './api';

export const DISCORD_STATUS: Record<DiscordState['link'], string> = {
  notConfigured: 'Pas encore connecté',
  offline: 'Discord n’est pas ouvert',
  connecting: 'Connexion…',
  loggedOut: 'Discord attend ton accord',
  authorizing: 'Réponds à la question dans Discord',
  connected: 'Connecté',
};

/** Same address as `REDIRECT_URI` in `src-tauri/src/discord/oauth.rs`. */
const REDIRECT = 'http://localhost';

interface Props {
  discord: DiscordState;
  onClose: () => void;
}

export function DiscordDialog({ discord, onClose }: Props) {
  const ref = useRef<HTMLDialogElement>(null);
  const [clientId, setClientId] = useState(discord.clientId);
  const [error, setError] = useState('');
  const { link } = discord;

  useEffect(() => {
    const dialog = ref.current;
    dialog?.showModal();
    return () => dialog?.close();
  }, []);

  const run = async (task: () => Promise<unknown>) => {
    setError('');
    try {
      await task();
    } catch (reason) {
      setError(errorMessage(reason));
    }
  };

  const isBusy = link === 'connecting' || link === 'authorizing';
  const problem = error || discord.error;

  return (
    <dialog
      ref={ref}
      onCancel={onClose}
      aria-label="Discord"
      className="m-auto w-[32rem] rounded-xl border border-line bg-panel p-5 text-ink shadow-2xl backdrop:bg-black/60"
    >
      <h2 className="text-base font-semibold">Discord</h2>

      {link === 'connected' ? (
        <p className="mt-3 leading-relaxed">
          Connecté en tant que <strong>{discord.user}</strong>. Garde Decklet ouvert : Discord annule les réglages
          faits par une application dès qu’elle se ferme.
        </p>
      ) : (
        <>
          <p className="mt-2 leading-relaxed text-muted">
            Discord demande une application à ton nom pour contrôler la voix. C’est gratuit, et à faire une seule fois.
          </p>
          <ol className="mt-4 flex list-decimal flex-col gap-3 pl-5 leading-relaxed">
            <li>
              Ouvre le portail Discord avec ton compte habituel, puis crée une application avec{' '}
              <strong>New Application</strong>. Son nom ne doit pas contenir « Discord ».
              <button type="button" className="control mt-2 flex items-center gap-2" onClick={() => void run(api.openDiscordPortal)}>
                <ExternalLink size={14} /> Ouvrir le portail
              </button>
            </li>
            <li>
              Dans le menu <strong>OAuth2</strong> de cette application :
              <ul className="mt-1 list-disc pl-5">
                <li>active <strong>Client public</strong> (Public Client) ;</li>
                <li>
                  dans <strong>Redirections</strong>, clique sur <strong>Ajouter Redirect</strong> et écris{' '}
                  <code className="rounded bg-raised px-1.5 py-0.5 text-xs select-text">{REDIRECT}</code> ;
                </li>
                <li>enregistre les modifications avec le bouton qui apparaît en bas de la page.</li>
              </ul>
            </li>
            <li>
              <label className="flex flex-col gap-1.5">
                <span>Copie ici l’<strong>Identifiant du client</strong> (Client ID) de cette page. Il n’est pas secret.</span>
                <input
                  className="control"
                  inputMode="numeric"
                  spellCheck={false}
                  placeholder="123456789012345678"
                  value={clientId}
                  onChange={(event) => setClientId(event.target.value)}
                />
              </label>
            </li>
            <li>Ouvre Discord, clique sur Connecter, puis accepte la demande affichée dans Discord.</li>
          </ol>
          {link !== 'notConfigured' && (
            <p role="status" className="mt-4 text-accent">{DISCORD_STATUS[link]}</p>
          )}
        </>
      )}

      {problem && <p role="alert" className="mt-3 leading-relaxed text-danger select-text">{problem}</p>}

      <div className="mt-5 flex justify-end gap-2">
        <button type="button" className="control" onClick={onClose}>Fermer</button>
        {link === 'connected' ? (
          <button type="button" className="control text-danger" onClick={() => void run(api.logoutDiscord)}>Déconnecter</button>
        ) : (
          <button
            type="button"
            className="control border-accent text-accent"
            disabled={isBusy || !clientId.trim()}
            onClick={() => void run(() => api.configureDiscord(clientId))}
          >
            Connecter
          </button>
        )}
      </div>
    </dialog>
  );
}
