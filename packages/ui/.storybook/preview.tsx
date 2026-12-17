import type { ComponentType } from 'react';
import '#ui/styles/index.css';

export default {
  parameters: { a11y: { test: 'error' }, layout: 'padded' },
  globalTypes: {
    theme: {
      description: 'Light or dark',
      toolbar: { title: 'Theme', items: ['light', 'dark'], dynamicTitle: true },
    },
  },
  initialGlobals: { theme: 'light' },
  decorators: [
    (
      Story: ComponentType,
      { globals }: { readonly globals: Readonly<Record<string, unknown>> },
    ) => {
      document.documentElement.dataset['theme'] = globals['theme'] === 'dark' ? 'dark' : 'light';
      return <Story />;
    },
  ],
};
