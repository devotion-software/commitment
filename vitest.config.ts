import { defineConfig } from 'vitest/config';
import { svelte, vitePreprocess } from '@sveltejs/vite-plugin-svelte';
import { svelteTesting } from '@testing-library/svelte/vite';
import { fileURLToPath } from 'node:url';

// Component tests need the plain `svelte()` plugin (the full SvelteKit plugin's
// CSS preprocessing breaks under Vitest), plus the `$lib` alias SvelteKit would
// otherwise provide. Style preprocessing is disabled (our `<style>` blocks are
// plain CSS) because Vitest's environment breaks Vite's `preprocessCSS`.
export default defineConfig({
  plugins: [
    svelte({ configFile: false, preprocess: vitePreprocess({ style: false }) }),
    svelteTesting(),
  ],
  resolve: {
    alias: {
      $lib: fileURLToPath(new URL('./src/lib', import.meta.url)),
    },
  },
  test: {
    environment: 'jsdom',
    globals: true,
    setupFiles: ['src/tests/setup.ts'],
    include: ['src/**/*.test.ts'],
    coverage: {
      provider: 'v8',
      reporter: ['text', 'lcov'],
      include: ['src/lib/**'],
    },
  },
});
