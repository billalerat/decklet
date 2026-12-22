import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import '../styles.css';
import { DeckView } from './deck-view';

const root = document.getElementById('root');
if (!root) throw new Error('#root is missing');
createRoot(root).render(
  <StrictMode>
    <DeckView />
  </StrictMode>,
);
