import tailwindcss from '@tailwindcss/vite';
import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

// The pages the shell loads from `dist`. The UI package's sources import each other through `#ui`.
export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: { alias: { '#ui': new URL('../../packages/ui/src', import.meta.url).pathname } },
  build: { rolldownOptions: { input: ['bar.html', 'overlay.html'] } },
});
