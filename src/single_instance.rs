//! Single-instance enforcement and foreground-activation IPC.
//!
//! Uses a per-user Unix domain socket (`$XDG_RUNTIME_DIR/neobuds-evo-pc.sock`,
//! falling back to `/tmp/neobuds-evo-pc-<uid>.sock`) so only one interactive
//! instance can run at a time. Launching a second instance notifies the running
//! instance to restore/raise its window to the foreground and exits immediately.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};

/// Signal delivered to the primary instance when a second launch requests focus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivateSignal {
    pub requested_tab: Option<String>,
}

#[cfg(unix)]
mod unix_impl {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::time::Duration;

    pub fn default_socket_path() -> PathBuf {
        if let Ok(dir) = std::env::var("XDG_RUNTIME_DIR") {
            if !dir.is_empty() {
                return PathBuf::from(dir).join("neobuds-evo-pc.sock");
            }
        }
        let uid = unsafe { libc::geteuid() };
        PathBuf::from(format!("/tmp/neobuds-evo-pc-{uid}.sock"))
    }

    pub struct SingleInstanceGuard {
        socket_path: PathBuf,
        rx: Receiver<ActivateSignal>,
        repaint_hook: Arc<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>>,
    }

    impl SingleInstanceGuard {
        pub fn set_repaint_callback(&self, repaint: Arc<dyn Fn() + Send + Sync>) {
            *self.repaint_hook.lock().unwrap() = Some(repaint);
        }

        pub fn try_recv(&self) -> Option<ActivateSignal> {
            self.rx.try_recv().ok()
        }
    }

    impl Drop for SingleInstanceGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.socket_path);
        }
    }

    pub enum AcquireResult {
        Primary(SingleInstanceGuard),
        ActivatedExisting,
    }

    fn send_activate(socket_path: &PathBuf, tab: Option<&str>) -> bool {
        let Ok(mut stream) = UnixStream::connect(socket_path) else {
            return false;
        };
        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
        let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
        let msg = match tab {
            Some(t) if !t.is_empty() => format!("ACTIVATE:{t}\n"),
            _ => "ACTIVATE\n".to_string(),
        };
        if stream.write_all(msg.as_bytes()).is_err() {
            return false;
        }
        let _ = stream.flush();
        let mut line = String::new();
        let mut reader = BufReader::new(stream);
        let _ = reader.read_line(&mut line);
        true
    }

    pub fn acquire_at(socket_path: PathBuf, requested_tab: Option<&str>) -> Option<AcquireResult> {
        // 1. If an existing instance is listening, ask it to come to the foreground.
        if send_activate(&socket_path, requested_tab) {
            return Some(AcquireResult::ActivatedExisting);
        }

        // 2. Otherwise remove any stale socket left behind by an unclean exit and bind.
        if socket_path.exists() {
            let _ = std::fs::remove_file(&socket_path);
        }

        let listener = match UnixListener::bind(&socket_path) {
            Ok(l) => l,
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
                // Lost a startup race with another instance; activate it instead.
                if send_activate(&socket_path, requested_tab) {
                    return Some(AcquireResult::ActivatedExisting);
                }
                return None;
            }
            Err(_) => return None,
        };

        let (tx, rx) = mpsc::channel::<ActivateSignal>();
        let repaint_hook: Arc<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>> =
            Arc::new(Mutex::new(None));
        let repaint_hook_bg = Arc::clone(&repaint_hook);

        std::thread::Builder::new()
            .name("single-instance-ipc".to_string())
            .spawn(move || {
                for incoming in listener.incoming() {
                    let Ok(mut stream) = incoming else {
                        break;
                    };
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(300)));
                    let mut line = String::new();
                    {
                        let mut reader = BufReader::new(&stream);
                        let _ = reader.read_line(&mut line);
                    }
                    let trimmed = line.trim();
                    if trimmed.starts_with("ACTIVATE") {
                        let tab = trimmed
                            .strip_prefix("ACTIVATE:")
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty());
                        let _ = tx.send(ActivateSignal { requested_tab: tab });
                        if let Some(cb) = repaint_hook_bg.lock().unwrap().as_ref() {
                            cb();
                        }
                        let _ = stream.write_all(b"OK\n");
                        let _ = stream.flush();
                    }
                }
            })
            .ok()?;

        Some(AcquireResult::Primary(SingleInstanceGuard {
            socket_path,
            rx,
            repaint_hook,
        }))
    }

    pub fn acquire(requested_tab: Option<&str>) -> Option<AcquireResult> {
        acquire_at(default_socket_path(), requested_tab)
    }
}

#[cfg(not(unix))]
mod fallback_impl {
    use super::*;

    pub struct SingleInstanceGuard;

    impl SingleInstanceGuard {
        pub fn set_repaint_callback(&self, _repaint: Arc<dyn Fn() + Send + Sync>) {}

        pub fn try_recv(&self) -> Option<ActivateSignal> {
            None
        }
    }

    pub enum AcquireResult {
        Primary(SingleInstanceGuard),
        ActivatedExisting,
    }

    pub fn acquire(_requested_tab: Option<&str>) -> Option<AcquireResult> {
        Some(AcquireResult::Primary(SingleInstanceGuard))
    }
}

#[cfg(unix)]
pub use unix_impl::{acquire, AcquireResult, SingleInstanceGuard};

#[cfg(not(unix))]
pub use fallback_impl::{acquire, AcquireResult, SingleInstanceGuard};

#[cfg(all(test, unix))]
mod tests {
    use super::unix_impl::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    fn unique_sock(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        PathBuf::from(format!("/tmp/neobuds-test-{tag}-{nanos}.sock"))
    }

    #[test]
    fn test_single_instance_activates_primary_and_cleans_stale_socket() {
        let sock = unique_sock("ipc");

        // Primary acquires lock
        let guard = match acquire_at(sock.clone(), None) {
            Some(AcquireResult::Primary(g)) => g,
            _ => panic!("expected primary instance"),
        };

        let woke = Arc::new(AtomicBool::new(false));
        let woke_clone = Arc::clone(&woke);
        guard.set_repaint_callback(Arc::new(move || {
            woke_clone.store(true, Ordering::SeqCst);
        }));

        // Second launch activates primary instead of becoming primary
        match acquire_at(sock.clone(), Some("controls")) {
            Some(AcquireResult::ActivatedExisting) => {}
            _ => panic!("expected second launch to activate existing instance"),
        }

        // Wait briefly for primary to receive signal
        let mut received = None;
        for _ in 0..20 {
            if let Some(sig) = guard.try_recv() {
                received = Some(sig);
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }

        let sig = received.expect("primary should receive activation signal");
        assert_eq!(sig.requested_tab.as_deref(), Some("controls"));
        assert!(woke.load(Ordering::SeqCst));

        // Dropping primary removes socket cleanly; a fresh launch becomes primary again
        drop(guard);
        assert!(!sock.exists());

        // Simulate stale socket file left over from crash
        std::fs::write(&sock, b"").unwrap();
        let guard2 = match acquire_at(sock.clone(), None) {
            Some(AcquireResult::Primary(g)) => g,
            _ => panic!("expected stale socket to be replaced by new primary"),
        };
        drop(guard2);
        assert!(!sock.exists());
    }
}
