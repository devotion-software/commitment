// Crash reporting for the webview. The DSN is read at build time from
// `VITE_SENTRY_DSN`; without it Sentry is never initialised and sends nothing.
import * as Sentry from '@sentry/svelte';
import type { HandleClientError } from '@sveltejs/kit';

const dsn = import.meta.env.VITE_SENTRY_DSN as string | undefined;

if (dsn) {
  Sentry.init({
    dsn,
    environment: import.meta.env.DEV ? 'development' : 'production',
    release: `commitment@${__APP_VERSION__}`,
  });
}

// Errors SvelteKit catches while loading or rendering a route. Uncaught errors
// and unhandled rejections elsewhere are picked up by Sentry's global handlers.
export const handleError: HandleClientError = ({ error }) => {
  if (dsn) Sentry.captureException(error);
};
