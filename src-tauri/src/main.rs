// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Crash reporting. The DSN is baked in at build time from `SENTRY_DSN`;
    // without it (local builds, forks) Sentry stays disabled and sends nothing.
    // The guard must live for the whole of `main` so queued events are flushed
    // on exit.
    let _sentry = option_env!("SENTRY_DSN")
        .filter(|dsn| !dsn.is_empty())
        .map(|dsn| {
            let mut options = sentry::ClientOptions::default();
            options.release = sentry::release_name!();
            options.environment = Some(
                if cfg!(debug_assertions) {
                    "development"
                } else {
                    "production"
                }
                .into(),
            );
            // Never attach usernames, IPs or similar to events.
            options.send_default_pii = false;
            sentry::init((dsn, options))
        });

    commitment_lib::run()
}
