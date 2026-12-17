import '#desktop/client/tauri/jitless.js';
import './overlay.css';
import { Overlay } from '@dove/ui/overlay';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { useStore } from 'zustand';
import { createStore as zustand } from 'zustand/vanilla';
import {
  createClient,
  type Display,
  onDisplay,
  onKey,
  reportBroken,
  reportPage,
} from '#desktop/client/tauri/index.js';
import { createStore } from '#desktop/run/store.js';
import { type Key, keyed, overlayView, unheard } from './marks.js';

const theme = window.matchMedia('(prefers-color-scheme: dark)');
const follow = () => {
  document.documentElement.dataset['theme'] = theme.matches ? 'dark' : 'light';
};
follow();
theme.addEventListener('change', follow);

// The shell says which display this page covers, once it hears the page; the page's own idea of its
// place on the screen is wrong in these panels.
const given = zustand<{ display: Display | null }>(() => ({ display: null }));
onDisplay((display) => given.setState({ display })).then(reportPage, () => {
  reportBroken('display_not_heard');
  reportPage();
});
const client = createClient();
const store = createStore(client, Date.now);
client.listen(store.getState().hear, store.getState().refuse);
// The key only clears and places the cursor here; the bar page alone acts on it.
const key = zustand<{ key: Key }>(() => ({ key: unheard }));
onKey(({ state, here }) =>
  key.setState({ key: keyed(key.getState().key, store.getState().run, state, here) }),
).catch(() => reportBroken('key_not_heard'));

function Page() {
  const run = useStore(store, (state) => state.run);
  const here = useStore(given, (state) => state.display);
  const pressed = useStore(key, (state) => state.key);
  if (here === null) return null;
  return (
    <Overlay
      view={overlayView(run, here, pressed)}
      width_pt={here.width_pt}
      height_pt={here.height_pt}
    />
  );
}

const root = document.getElementById('overlay');
if (root === null) throw new Error('overlay.html has no #overlay');
createRoot(root).render(
  <StrictMode>
    <Page />
  </StrictMode>,
);
