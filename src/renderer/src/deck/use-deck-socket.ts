import { useCallback, useEffect, useRef, useState } from 'react';
import type { DeckState } from '@shared/model';
import type { DeckEvent, DeckInput } from '@shared/protocol';
import { usePresentationState } from '../components/use-presentation';
import { useFeedback } from '../components/use-feedback';

const RETRY_MIN_MS = 500;
const RETRY_MAX_MS = 5000;
const token = new URLSearchParams(location.search).get('token') ?? '';

export const deckImageUrl = (file: string) => `/images/${file}?token=${encodeURIComponent(token)}`;

/** Keeps a WebSocket open to the app, and reconnects by itself. */
export function useDeckSocket() {
  const [state, setState] = useState<DeckState | null>(null);
  const [connected, setConnected] = useState(false);
  const [failed, setFailed] = useState(false);
  const { feedback, show } = useFeedback();
  const { presentation, receive } = usePresentationState();
  const socketRef = useRef<WebSocket | null>(null);

  useEffect(() => {
    let stopped = false;
    let delay = RETRY_MIN_MS;
    let timer: number | undefined;

    const connect = () => {
      const scheme = location.protocol === 'https:' ? 'wss' : 'ws';
      const socket = new WebSocket(`${scheme}://${location.host}/ws?token=${encodeURIComponent(token)}`);
      socketRef.current = socket;
      socket.onopen = () => {
        delay = RETRY_MIN_MS;
        setConnected(true);
        setFailed(false);
      };
      socket.onmessage = ({ data }: MessageEvent<string>) => {
        const message = JSON.parse(data) as DeckEvent;
        if (message.type === 'state') setState(message.state);
        else if (message.type === 'feedback') show(message.keyId, message.outcome);
        else receive(message);
      };
      socket.onclose = () => {
        if (stopped) return;
        setConnected(false);
        setFailed(true);
        timer = window.setTimeout(connect, delay);
        delay = Math.min(delay * 2, RETRY_MAX_MS);
      };
    };
    connect();

    return () => {
      stopped = true;
      window.clearTimeout(timer);
      socketRef.current?.close();
    };
  }, [show, receive]);

  const send = useCallback((message: DeckInput) => {
    const socket = socketRef.current;
    if (socket?.readyState === WebSocket.OPEN) socket.send(JSON.stringify(message));
  }, []);

  return { state, feedback, presentation, connected, failed, send };
}
