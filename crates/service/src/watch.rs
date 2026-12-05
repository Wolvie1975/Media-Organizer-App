//! Live watching: inotify (Linux) or ReadDirectoryChangesW (Windows) via
//! `notify`, debounced for 2 seconds, then applied with `scan::apply_paths`.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::Duration;

use notify_debouncer_full::notify::RecursiveMode;
use notify_debouncer_full::{DebounceEventResult, new_debouncer};
use tokio::sync::mpsc;

use crate::scan;
use crate::state::{Shared, blocking};

const DEBOUNCE: Duration = Duration::from_secs(2);

/// Runs forever; rebuilds the watches whenever `watch_restart` is signalled.
pub async fn run(state: Shared) {
    loop {
        let restart = state.watch_restart.notified();
        tokio::pin!(restart);
        restart.as_mut().enable();

        if !state.settings().scan.watch_live {
            state.watching.store(false, Ordering::Relaxed);
            restart.await;
            continue;
        }
        let (tx, mut rx) = mpsc::unbounded_channel::<DebounceEventResult>();
        let mut debouncer = match new_debouncer(DEBOUNCE, None, move |res| {
            let _ = tx.send(res);
        }) {
            Ok(d) => d,
            Err(e) => {
                state.log("error", &format!("live watching unavailable: {e}"));
                state.watching.store(false, Ordering::Relaxed);
                restart.await;
                continue;
            }
        };

        let drives = state.db(|c| c.drives()).unwrap_or_default();
        let mut watched = 0;
        for d in drives.iter().filter(|d| d.mounted) {
            match debouncer.watch(&d.root, RecursiveMode::Recursive) {
                Ok(()) => watched += 1,
                Err(e) => state.log(
                    "error",
                    &format!(
                        "{}: cannot watch {} ({e}); if this says 'no space left', raise fs.inotify.max_user_watches",
                        d.label, d.root
                    ),
                ),
            }
        }
        state.watching.store(watched > 0, Ordering::Relaxed);
        tracing::info!("watching {watched} drive(s)");

        loop {
            tokio::select! {
                _ = &mut restart => break,
                msg = rx.recv() => {
                    let Some(res) = msg else { break };
                    let paths = collect_paths(res);
                    if paths.is_empty() {
                        continue;
                    }
                    let st = state.clone();
                    if let Err(e) = blocking(move || scan::apply_paths(&st, &paths)).await {
                        state.log("error", &format!("applying live changes failed: {e:#}"));
                    }
                }
            }
        }
        drop(debouncer);
    }
}

fn collect_paths(res: DebounceEventResult) -> Vec<PathBuf> {
    match res {
        Ok(events) => {
            let set: BTreeSet<PathBuf> = events.into_iter().flat_map(|e| e.event.paths).collect();
            set.into_iter().collect()
        }
        Err(errors) => {
            for e in errors {
                tracing::warn!("watch error: {e}");
            }
            Vec::new()
        }
    }
}
