import { Island, type Placement } from '@dove/ui/island';
import { useEffect, useRef, useState, type RefObject } from 'react';
import { useStore } from 'zustand';
import type { StoreApi } from 'zustand/vanilla';
import type { Island as Rect, Placed, Pointer, Shortcut } from '#desktop/client/tauri/index.js';
import type { Island as Store } from '#desktop/run/store.js';
import { ENDED_MS, START_MS, islandView } from '#desktop/run/view.js';

/** What the shell gives the bar page and takes back from it. */
export type Shell = {
  readonly onShortcut: (
    hear: (shortcut: Shortcut) => void,
    refuse: () => void,
  ) => Promise<() => void>;
  readonly onPlaced: (hear: (placed: Placed) => void, refuse: () => void) => Promise<() => void>;
  readonly onPointer: (hear: (pointer: Pointer) => void, refuse: () => void) => Promise<() => void>;
  readonly drawn: (
    island: Rect,
    run: boolean,
    press_ms: number | null,
    typing: boolean,
  ) => Promise<void>;
};

type Where = { readonly placement: Placement; readonly notch_pt: number };

const whereOf = (placed: Placed): Where => {
  switch (placed.shape) {
    case 'notch':
      return { placement: 'notch', notch_pt: placed.width };
    case 'menu_bar':
      return { placement: 'flat', notch_pt: 0 };
    case 'full_screen':
      return { placement: 'full_screen', notch_pt: 0 };
    default:
      placed satisfies never;
      throw new Error('unreachable');
  }
};

/** Listens to the shell while mounted; a listener the shell refused, or a payload off its schema, shows as refused. */
function useShell<T>(
  listen: (hear: (value: T) => void, refuse: () => void) => Promise<() => void>,
  hear: (value: T) => void,
  refuse: () => void,
) {
  const latest = useRef(hear);
  latest.current = hear;
  useEffect(() => {
    const off = listen((value) => latest.current(value), refuse);
    off.catch(refuse);
    return () => {
      off.then((unlisten) => unlisten(), refuse);
    };
  }, [listen, refuse]);
}

// The island writes its drawn size on itself as `WxH`.
const sizeIn = (root: HTMLElement | null) => {
  const size = root?.querySelector('[data-size]')?.getAttribute('data-size') ?? '0x0';
  const [w = 0, h = 0] = size.split('x').map(Number);
  return { w, h };
};

/** After a draw, says the island's rectangle to the shell, only when it, the run, the press it answers or the open field changed. */
function useDrawn(
  root: RefObject<HTMLDivElement | null>,
  where: Where,
  run: boolean,
  press: number | null,
  typing: boolean,
  shell: Shell,
  refuse: () => void,
) {
  const sent = useRef('');
  useEffect(() => {
    const element = root.current;
    const say = () => {
      const { w, h } = sizeIn(element);
      const top = where.placement === 'notch' ? 0 : 3;
      const island = { x: (window.innerWidth - w) / 2, y: 0, width: w, height: h + top };
      const key = JSON.stringify([island, run, press, typing]);
      if (key === sent.current) return;
      sent.current = key;
      shell.drawn(island, run, press, typing).catch(refuse);
    };
    say();
    const watch = new MutationObserver(say);
    if (element)
      watch.observe(element, { attributes: true, attributeFilter: ['data-size'], subtree: true });
    return () => watch.disconnect();
  }, [root, where, run, press, typing, shell, refuse]);
}

/** Time moves the island while a run goes or has just ended: its sentence folds, then it rests. */
function useClock(store: Store, now: () => number) {
  const [at, setAt] = useState(now);
  const { run } = store;
  const live =
    (run.run !== null && run.ending === null) ||
    (run.ended_ms !== null && at - run.ended_ms < ENDED_MS) ||
    at - store.bar.opened_ms < START_MS;
  useEffect(() => {
    setAt(now());
    if (!live) return undefined;
    const tick = setInterval(() => setAt(now()), 200);
    return () => clearInterval(tick);
  }, [live, store.run, store.bar, now]);
  return at;
}

function useEscape(escape: () => void) {
  useEffect(() => {
    const key = (event: KeyboardEvent) => {
      if (event.key === 'Escape') escape();
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, [escape]);
}

/** The bar page: the island, fed by the store, placed by the shell. */
export function Bar(props: {
  readonly store: StoreApi<Store>;
  readonly shell: Shell;
  readonly now: () => number;
}) {
  const { shell, now } = props;
  const state = useStore(props.store);
  const [where, setWhere] = useState<Where>({ placement: 'flat', notch_pt: 0 });
  const root = useRef<HTMLDivElement>(null);
  const at = useClock(state, now);
  const { refuse, escape } = state;
  useShell(
    shell.onShortcut,
    (key) => {
      if (key.state === 'pressed') state.press(key.at_ms);
      else if (key.state === 'released') state.release(key.at_ms);
      else state.taken();
    },
    refuse,
  );
  useShell(shell.onPlaced, (placed) => setWhere(whereOf(placed)), refuse);
  useShell(shell.onPointer, (pointer) => state.point(pointer.over), refuse);
  useDrawn(
    root,
    where,
    state.run.run !== null && state.run.ending === null,
    state.bar.held?.at ?? null,
    state.bar.typing !== null || state.bar.answering,
    shell,
    refuse,
  );
  useEscape(escape);
  return (
    <div ref={root} className="bar">
      <Island
        placement={where.placement}
        notch_pt={where.notch_pt}
        view={islandView(state.run, state.bar, at)}
        answering={state.bar.answering}
        onAct={state.act}
        onAnswer={state.answer}
        onWords={state.words}
        onStart={state.start}
      />
    </div>
  );
}
