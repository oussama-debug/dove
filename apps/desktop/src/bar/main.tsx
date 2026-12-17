import '#desktop/client/tauri/jitless.js';
import './bar.css';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import {
  createClient,
  drawn,
  onPlaced,
  onPointer,
  onShortcut,
  reportPage,
} from '#desktop/client/tauri/index.js';
import { createStore } from '#desktop/run/store.js';
import { Bar } from './bar.js';

const theme = window.matchMedia('(prefers-color-scheme: dark)');
const follow = () => {
  document.documentElement.dataset['theme'] = theme.matches ? 'dark' : 'light';
};
follow();
theme.addEventListener('change', follow);

reportPage();
const client = createClient();
const store = createStore(client, Date.now);
client.listen(store.getState().hear, store.getState().refuse);
const shell = { onShortcut, onPlaced, onPointer, drawn };

const root = document.getElementById('bar');
if (root === null) throw new Error('bar.html has no #bar');
createRoot(root).render(
  <StrictMode>
    <Bar store={store} shell={shell} now={Date.now} />
  </StrictMode>,
);
