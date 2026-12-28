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
        panel: token('panel'),
        canvas: token('canvas'),
        shell: token('shell'),
        'shell-accent': token('shell-accent'),
        'input-border': token('input-border'),
        progress: token('progress'),
        working: token('working'),
        'working-ink': token('working-ink'),
        attention: token('attention'),
        'notice-worker': token('notice-worker'),
        unread: token('unread'),
        'git-added': token('git-added'),
        'git-modified': token('git-modified'),
        'git-deleted': token('git-deleted'),
        // Chat tokens are precomposed colors (color-mix), so no alpha modifier.
        'chat-canvas': 'var(--chat-canvas)',
        'chat-fg': 'var(--chat-fg)',
        'chat-fg-strong': 'var(--chat-fg-strong)',
        'chat-user-surface': 'var(--chat-user-surface)',
        'chat-user-border': 'var(--chat-user-border)',
        'chat-composer-surface': 'var(--chat-composer-surface)',
        'chat-composer-border': 'var(--chat-composer-border)',
        'chat-code-surface': 'var(--chat-code-surface)',
      },
      borderRadius: {
        DEFAULT: '10px',
        sm: '6px',
        md: '8px',
        lg: '10px',
        xl: '12px',
      },
      boxShadow: {
        floating: 'var(--shadow-floating)',
      },
      fontSize: {
        '2xs': ['11px', { lineHeight: '1.4' }],
        '3xs': ['10px', { lineHeight: '1.4' }],
      },
      animation: {
        spin: 'spin 1s steps(12, end) infinite',
      },
      // Layering scale: use these names instead of raw z-* numbers.
      zIndex: {
        header: '20',
        drawer: '40',
        modal: '50',
        popover: '60',
      },
      fontFamily: {
        sans: ['"Geist Variable"', 'Geist', 'ui-sans-serif', 'system-ui', '-apple-system', 'Segoe UI', 'Roboto', 'sans-serif'],
        mono: ['"Geist Mono Variable"', '"Geist Mono"', '"JetBrains Mono"', 'ui-monospace', 'SFMono-Regular', 'Menlo', 'Consolas', 'monospace'],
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
