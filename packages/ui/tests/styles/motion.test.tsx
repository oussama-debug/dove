import { readFileSync } from 'node:fs';
import { describe, expect, test } from 'vitest';

// Read from disk: the test runner hands every imported style sheet over empty.
const sheet = (name: string) =>
  readFileSync(`${import.meta.dirname}/../../src/styles/${name}`, 'utf8');

const LIGHT = sheet('light.css');
const MARKS = sheet('marks.css');

describe('the island', () => {
  test('its working word carries a band of light every 1.1 s', () => {
    expect(LIGHT).toMatch(
      /\.od-island \.k b\.sheen \{[^}]*animation: od-sheen 1100ms linear infinite;/,
    );
    expect(LIGHT).toMatch(/@keyframes od-sheen \{\s*from \{\s*background-position: 100% 0;/);
  });

  test('its working line carries a slow light along it', () => {
    expect(LIGHT).toMatch(
      /\.od-island \.hal\.agent\.thin \.rim::after \{[^}]*animation: od-sweep \d+ms linear infinite;/,
    );
  });

  test('it shakes once, 6 px for 3 cycles in 0.4 s, when it fails', () => {
    expect(LIGHT).toMatch(/\.od-island\[data-tone='bad'\] \.anchor \{\s*animation: od-shake 400ms/);
    expect(LIGHT).toMatch(
      /@keyframes od-shake \{(\s*[\d.]+% \{\s*transform: translateX\(-?6px\);\s*\}){6}\s*\}/,
    );
  });

  test('with less motion, nothing in it animates', () => {
    expect(LIGHT).toMatch(
      /@media \(prefers-reduced-motion: reduce\) \{\s*\.od-island \*,\s*\.od-island \*::after \{[^}]*animation: none !important;/,
    );
  });
});

describe('the marks', () => {
  test('a 28% black edge is the one colour under every line', () => {
    expect(MARKS).toMatch(/\.od-overlay \{[^}]*--edge: rgba\(0, 0, 0, 0\.28\);/);
  });

  test.each(['target', 'highlight', 'reading', 'was_here', 'drop_here'])(
    'the %s ring has that edge',
    (ring) => {
      expect(MARKS).toMatch(new RegExp(`\\.rg\\.${ring}[^{]*\\{[^}]*var\\(--edge\\)`));
    },
  );

  test('a reading ring has its line and edge, and no glow', () => {
    expect(MARKS).toMatch(
      /\.rg\.reading \{\s*box-shadow:\s*0 0 0 1\.5px var\(--a\),\s*0 0 0 2\.5px var\(--edge\),\s*inset 0 0 0 1px var\(--edge\);\s*\}/,
    );
  });

  test('a dashed ring has its edge, and no glow', () => {
    expect(MARKS).toMatch(
      /\.rg\.was_here,\s*\.od-overlay \.rg\.drop_here \{\s*border: 2px dashed var\(--hot\);\s*box-shadow:\s*0 0 0 1px var\(--edge\),\s*inset 0 0 0 1px var\(--edge\);\s*\}/,
    );
  });

  test('an arrow draws on over 450 ms, easing out, its head at 80%', () => {
    expect(MARKS).toMatch(/\.od-overlay \{[^}]*--draw: cubic-bezier\(0\.33, 1, 0\.68, 1\);/);
    expect(MARKS).toMatch(/\.arrow \.draw \{[^}]*animation: od-draw 450ms var\(--draw\)/);
    expect(MARKS).toMatch(
      /\.arrow \.head \{\s*animation: od-in \d+ms var\(--out\) 360ms backwards;/,
    );
  });

  test('a press lands as a ring that grows from 0.4 to 1.6 and fades over 0.6 s', () => {
    expect(MARKS).toMatch(/\.od-overlay \.press \{[^}]*animation: od-press 600ms/);
    expect(MARKS).toMatch(
      /@keyframes od-press \{\s*from \{\s*transform: scale\(0\.4\);\s*\}\s*to \{\s*transform: scale\(1\.6\);\s*opacity: 0;/,
    );
  });

  test('with less motion, a press only fades and an arrow is drawn whole at once', () => {
    expect(MARKS).toMatch(
      /@media \(prefers-reduced-motion: reduce\) \{[^@]*\.od-overlay \.press \{\s*animation: od-gone[^}]*\}\s*\.od-overlay \.arrow \.draw,\s*\.od-overlay \.arrow \.head \{\s*animation: none;/,
    );
  });
});
