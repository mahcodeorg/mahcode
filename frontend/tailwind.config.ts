import type { Config } from 'tailwindcss';
import plugin from 'tailwindcss/plugin';

// Colors resolve to CSS custom properties defined in src/index.css so the
// light and dark palettes switch with `prefers-color-scheme` automatically.
const token = (name: string) => `rgb(var(--${name}) / <alpha-value>)`;

export default {
  darkMode: [
    'variant',
    [
      '&:where([data-theme="dark"], [data-theme="dark"] *)',
      '@media (prefers-color-scheme: dark) { &:where(:not([data-theme="light"], [data-theme="light"] *)) }',
    ],
  ],
  content: ['./index.html', './src/**/*.{ts,tsx}'],
  theme: {
    extend: {
      colors: {
        bg: token('bg'),
        surface: token('surface'),
        raised: token('raised'),
        border: token('border'),
        fg: token('fg'),
        muted: token('muted'),
        faint: token('faint'),
        accent: token('accent'),
        'accent-fg': token('accent-fg'),
        danger: token('danger'),
        success: token('success'),
        warn: token('warn'),
      },
      // Layering scale: use these names instead of raw z-* numbers.
      zIndex: {
        header: '20',
        drawer: '40',
        modal: '50',
        popover: '60',
      },
      fontFamily: {
        sans: ['Inter', 'ui-sans-serif', 'system-ui', '-apple-system', 'Segoe UI', 'Roboto', 'sans-serif'],
        mono: ['"JetBrains Mono"', 'ui-monospace', 'SFMono-Regular', 'Menlo', 'Consolas', 'monospace'],
      },
    },
  },
  plugins: [
    // `can-hover:` for mouse/trackpad devices, `touch:` for devices without hover.
    plugin(({ addVariant }) => {
      addVariant('can-hover', '@media (hover: hover)');
      addVariant('touch', '@media (hover: none)');
    }),
  ],
} satisfies Config;
