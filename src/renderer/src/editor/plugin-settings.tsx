import { useEffect, useRef, useState } from 'react';
import { api, errorMessage } from './api';

interface Props {
  keyId: string;
  name: string;
  onError: (message: string) => void;
}

const MIN_HEIGHT = 40;
const MAX_HEIGHT = 4000;

/** The property inspector of a plugin: its own web page, isolated from the editor. */
export function PluginSettings({ keyId, name, onError }: Props) {
  const frame = useRef<HTMLIFrameElement>(null);
  const [url, setUrl] = useState<string | null>(null);
  const [height, setHeight] = useState(MIN_HEIGHT);

  useEffect(() => {
    let cancelled = false;
    api.openInspector(keyId).then(
      (address) => !cancelled && setUrl(address),
      (reason: unknown) => onError(errorMessage(reason)),
    );
    return () => {
      cancelled = true;
    };
  }, [keyId, onError]);

  useEffect(() => {
    const onMessage = ({ source, data }: MessageEvent<{ type?: unknown; height?: unknown } | null>) => {
      if (source !== frame.current?.contentWindow || data?.type !== 'decklet-height') return;
      if (typeof data.height === 'number') setHeight(Math.min(MAX_HEIGHT, Math.max(MIN_HEIGHT, data.height)));
    };
    window.addEventListener('message', onMessage);
    return () => window.removeEventListener('message', onMessage);
  }, []);

  if (!url) return null;
  return (
    <iframe
      ref={frame}
      src={url}
      title={`Réglages de ${name}`}
      // Everything a settings page needs, but not replacing the editor itself.
      sandbox="allow-scripts allow-same-origin allow-forms allow-modals allow-popups allow-popups-to-escape-sandbox allow-downloads"
      // Dark like the official software, for which these pages are made: a screen set in the panel.
      className="-mx-2 box-content w-[calc(100%+1rem)] rounded-lg py-2 bg-[#1a1c1f] shadow-[inset_0_1px_3px_#000]"
      style={{ height, colorScheme: 'dark' }}
    />
  );
}
