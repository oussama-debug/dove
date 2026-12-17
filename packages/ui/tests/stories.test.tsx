import { render } from '@testing-library/react';
import axe from 'axe-core';
import type { ReactNode } from 'react';
import { describe, expect, test } from 'vitest';

// A story file exports its title as default and each story as an object with a render function.
const files = import.meta.glob<Readonly<Record<string, { readonly render?: () => ReactNode }>>>(
  '../src/**/*.stories.tsx',
  {
    eager: true,
  },
);

const stories = Object.entries(files).flatMap(([file, module]) =>
  Object.entries(module).flatMap(([name, story]) =>
    story.render ? [{ file, name, render: story.render }] : [],
  ),
);

test('stories are found', () => {
  expect(stories.length).toBeGreaterThan(0);
});

describe.each(['light', 'dark'])('%s', (theme) => {
  test.each(stories)('$file $name has no axe violation', async ({ render: story }) => {
    document.documentElement.dataset['theme'] = theme;
    const { container } = render(<>{story()}</>);
    const { violations } = await axe.run(container);
    expect(violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(', ')}`)).toEqual([]);
  });
});
