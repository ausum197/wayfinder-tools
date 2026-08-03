//! `wayfinder-watch` — the shared filesystem-watch primitive.
//!
//! Recursively watches a root and forwards the **affected paths** on a channel. The
//! receiver is drained (and coalesced) by the consumer; a burst of filesystem events
//! collapses into a single reload there, so this side just forwards.
//!
//! Forwarding paths (rather than a bare `()` signal) lets a consumer drop events that
//! land under its own output directory — the `wayfinder-html` generator writes into
//! the watched tree, so without this its own writes would loop the watcher. Consumers
//! that only need "did anything change?" (the TUI) ignore the payload.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

use notify::{RecommendedWatcher, RecursiveMode, Watcher};

/// Start watching `root`. The returned watcher must be kept alive for events to flow;
/// dropping it stops the watch. Returns `None` if the platform watcher can't start, in
/// which case the caller still runs — just without live reload.
///
/// Each message carries the paths the underlying event touched.
pub fn spawn(root: &Path) -> Option<(RecommendedWatcher, Receiver<Vec<PathBuf>>)> {
    let (tx, rx) = mpsc::channel();

    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        if let Ok(event) = res {
            // Coalescing happens on the receiving end; just forward the touched paths.
            let _ = tx.send(event.paths);
        }
    })
    .ok()?;

    watcher.watch(root, RecursiveMode::Recursive).ok()?;
    Some((watcher, rx))
}

/// The deterministic self-write guard: `true` when a non-empty event batch touches
/// **only** paths under `dir`. A consumer whose own writes land in `dir` skips the
/// batch when this holds, so its writes never trigger a regeneration — while a real
/// edit elsewhere (even mixed into the same batch) still gets through.
pub fn all_within(paths: &[PathBuf], dir: &Path) -> bool {
    !paths.is_empty() && paths.iter().all(|p| p.starts_with(dir))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::mpsc::RecvTimeoutError;
    use std::time::{Duration, Instant};

    #[test]
    fn spawn_forwards_a_changed_path() {
        let dir = std::env::temp_dir().join(format!("wayfinder-watch-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let (_watcher, rx) = spawn(&dir).expect("platform watcher should start");

        // Trigger a change under the watched root.
        let file = dir.join("note.md");
        fs::write(&file, "hello").unwrap();

        // The watcher must forward at least one batch mentioning the file. Filesystem
        // events can arrive in several batches (and macOS coalesces), so keep draining
        // until the deadline.
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut saw_it = false;
        while Instant::now() < deadline {
            match rx.recv_timeout(Duration::from_millis(500)) {
                Ok(paths) => {
                    if paths.iter().any(|p| p.ends_with("note.md")) {
                        saw_it = true;
                        break;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    // Nudge again in case the first write was missed while subscribing.
                    let _ = fs::write(&file, "hello again");
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        assert!(saw_it, "watcher never forwarded the changed path");
    }

    #[test]
    fn all_within_flags_pure_output_batches() {
        let out = Path::new("/root/site");
        assert!(all_within(
            &[PathBuf::from("/root/site/index.html"), PathBuf::from("/root/site/a/tree.html")],
            out
        ));
    }

    #[test]
    fn all_within_lets_real_edits_through() {
        let out = Path::new("/root/site");
        // A map edit mixed with output writes must NOT be ignored.
        assert!(!all_within(
            &[PathBuf::from("/root/site/index.html"), PathBuf::from("/root/a/map.md")],
            out
        ));
        // An empty batch is never a pure-output batch.
        assert!(!all_within(&[], out));
    }
}
