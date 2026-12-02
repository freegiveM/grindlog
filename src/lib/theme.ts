export type Theme = 'system' | 'light' | 'dark';

/** Cached so the first paint already uses the right theme. */
const CACHE_KEY = 'grindlog.theme';
const DARK = '(prefers-color-scheme: dark)';

let current: Theme = 'system';

const prefersDark = () => typeof matchMedia !== 'undefined' && matchMedia(DARK).matches;

function paint() {
  const dark = current === 'dark' || (current === 'system' && prefersDark());
  const root = document.documentElement;
  root.classList.toggle('theme-night', dark);
  root.style.colorScheme = dark ? 'dark' : 'light';
}

export function applyTheme(theme: Theme) {
  current = theme;
  try {
    localStorage.setItem(CACHE_KEY, theme);
  } catch {
    // Storage unavailable: the theme still applies for this session.
  }
  paint();
}

/** Applies the cached theme and follows OS changes while set to `system`. */
export function initTheme() {
  try {
    const cached = localStorage.getItem(CACHE_KEY);
    if (cached === 'light' || cached === 'dark' || cached === 'system') current = cached;
  } catch {
    // Keep the default.
  }
  paint();
  if (typeof matchMedia !== 'undefined') {
    matchMedia(DARK).addEventListener('change', () => current === 'system' && paint());
  }
}
