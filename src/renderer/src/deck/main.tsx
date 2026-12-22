import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import '../styles.css';
import { DeckView } from './deck-view';

const root = document.getElementById('root');
if (!root) throw new Error('#root is missing');
// A long press must never open the menu of the browser.
document.addEventListener('contextmenu', (event) => event.preventDefault());
createRoot(root).render(
  <StrictMode>
    <DeckView />
  </StrictMode>,
);
