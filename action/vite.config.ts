import { defineConfig } from 'vitest/config';
import { builtinModules } from 'node:module';

export default defineConfig({
  build: {
    lib: {
      entry: 'src/index.ts',
      fileName: 'index',
      formats: ['cjs']
    },
    rollupOptions: {
      external: [...builtinModules, ...builtinModules.map((m) => `node:${m}`)]
    },
    sourcemap: true
  },
  test: {
    coverage: {
      exclude: ['src/tests/**'],
      include: ['src/**/*.ts'],
      reporter: ['text', 'lcov']
    },
    include: ['src/tests/**/*.test.ts']
  }
});
