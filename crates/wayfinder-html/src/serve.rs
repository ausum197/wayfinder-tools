//! Watch mode and the localhost live-reload helper (spec §4.5).
//!
//! `--watch` regenerates the whole site on change and live-reloads open browsers. The
//! reload channel is a tiny hand-rolled `std::net` HTTP + **SSE** server (blocking,
//! single-threaded accept loop, a thread per connection) — no async runtime, no
//! websocket dep. Watch-mode pages carry an injected `EventSource` that calls
//! `location.reload()` on a change event: a full reload (pan/zoom resets), only ever on
//! a real regen. The self-write loop is guarded deterministically —
//! [`wayfinder_watch::all_within`] drops event batches that touch only our output dir.

use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use wayfinder_core::model;

/// First port to try for the live-reload server; auto-bumps if taken.
const DEFAULT_PORT: u16 = 8317;
/// Settle window after the first change event, so a mid-save burst isn't read half-written.
const SETTLE: Duration = Duration::from_millis(150);

type Clients = Arc<Mutex<Vec<TcpStream>>>;

/// Run watch mode: bind the live-reload server (auto-bumping the port), print where it's
/// listening, then serve until interrupted. Blocks forever (Ctrl-C to quit).
pub fn run(root: PathBuf, out_dir: PathBuf, initial_theme: String) -> io::Result<()> {
    let (listener, port) = bind_auto()?;
    println!(
        "wayfinder-html: watching {} → {}\n  live reload on http://127.0.0.1:{}/  (Ctrl-C to stop)",
        root.display(),
        out_dir.display(),
        port
    );
    serve(listener, root, out_dir, initial_theme)
}

/// The server core, over an already-bound listener: an initial full generation, a watch
/// thread that regenerates + live-reloads on change, and the connection accept loop.
/// Blocks forever. Split out so tests can drive it on an ephemeral port.
pub fn serve(
    listener: TcpListener,
    root: PathBuf,
    out_dir: PathBuf,
    initial_theme: String,
) -> io::Result<()> {
    regen(&root, &out_dir, &initial_theme)?;

    let clients: Clients = Arc::new(Mutex::new(Vec::new()));

    {
        let (root, out_dir, clients, theme) =
            (root.clone(), out_dir.clone(), clients.clone(), initial_theme.clone());
        thread::spawn(move || watch_loop(root, out_dir, clients, theme));
    }

    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let (out_dir, clients) = (out_dir.clone(), clients.clone());
        thread::spawn(move || {
            let _ = handle(stream, &out_dir, &clients);
        });
    }
    Ok(())
}

/// Reload the maps from disk and rewrite the whole site (watch-mode pages, so they carry
/// the reload script). Called for the initial gen and on every settled change.
pub fn regen(root: &Path, out_dir: &Path, initial_theme: &str) -> io::Result<()> {
    let maps = model::load_root(root)?;
    crate::site::generate_full(&maps, root, out_dir, true, initial_theme)?;
    Ok(())
}

fn watch_loop(root: PathBuf, out_dir: PathBuf, clients: Clients, initial_theme: String) {
    let Some((_watcher, rx)) = wayfinder_watch::spawn(&root) else {
        eprintln!("wayfinder-html: filesystem watch unavailable — live reload is off");
        return;
    };

    loop {
        // Block for the first event, then drain a settle window's worth.
        let mut paths = match rx.recv() {
            Ok(p) => p,
            Err(_) => return, // watcher dropped
        };
        thread::sleep(SETTLE);
        while let Ok(mut more) = rx.try_recv() {
            paths.append(&mut more);
        }

        // Deterministic self-write guard: ignore batches that touch only our output.
        if wayfinder_watch::all_within(&paths, &out_dir) {
            continue;
        }

        match regen(&root, &out_dir, &initial_theme) {
            Ok(()) => {
                println!("wayfinder-html: change detected — regenerated site");
                broadcast(&clients);
            }
            Err(e) => eprintln!("wayfinder-html: regen failed: {e}"),
        }
    }
}

/// Push one SSE `change` event to every connected browser, dropping any that have gone.
fn broadcast(clients: &Clients) {
    let mut guard = clients.lock().unwrap();
    guard.retain_mut(|s| {
        s.write_all(b"event: change\ndata: 1\n\n")
            .and_then(|_| s.flush())
            .is_ok()
    });
}

fn handle(mut stream: TcpStream, out_dir: &Path, clients: &Clients) -> io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request = String::new();
    reader.read_line(&mut request)?;
    // Drain the remaining request headers so the client sees a clean read.
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line)?;
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
    }

    let path = request.split_whitespace().nth(1).unwrap_or("/");

    if path == "/__reload" {
        let head = "HTTP/1.1 200 OK\r\n\
             Content-Type: text/event-stream\r\n\
             Cache-Control: no-cache\r\n\
             Connection: keep-alive\r\n\r\n";
        stream.write_all(head.as_bytes())?;
        stream.write_all(b": connected\n\n")?;
        stream.flush()?;
        // Hand the socket to the broadcaster; it stays open until the client leaves.
        clients.lock().unwrap().push(stream);
        return Ok(());
    }

    serve_file(stream, out_dir, path)
}

fn serve_file(mut stream: TcpStream, out_dir: &Path, path: &str) -> io::Result<()> {
    let rel = path.split('?').next().unwrap_or("/").trim_start_matches('/');
    let rel = if rel.is_empty() { "index.html" } else { rel };

    // Never serve outside the output dir.
    if rel.split('/').any(|c| c == ".." || c.is_empty()) {
        return respond(&mut stream, "404 Not Found", "text/plain", b"not found");
    }

    let full = out_dir.join(rel);
    match fs::read(&full) {
        Ok(bytes) => {
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                content_type(&full),
                bytes.len()
            );
            stream.write_all(head.as_bytes())?;
            stream.write_all(&bytes)?;
            stream.flush()
        }
        Err(_) => respond(&mut stream, "404 Not Found", "text/plain", b"not found"),
    }
}

fn respond(stream: &mut TcpStream, status: &str, ct: &str, body: &[u8]) -> io::Result<()> {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|s| s.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("svg") => "image/svg+xml",
        _ => "text/plain; charset=utf-8",
    }
}

fn bind_auto() -> io::Result<(TcpListener, u16)> {
    for offset in 0..50u16 {
        let port = DEFAULT_PORT + offset;
        if let Ok(listener) = TcpListener::bind(("127.0.0.1", port)) {
            return Ok((listener, port));
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AddrInUse,
        "no free port for the live-reload server",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn content_type_maps_extensions() {
        assert_eq!(content_type(Path::new("a/index.html")), "text/html; charset=utf-8");
        assert_eq!(content_type(Path::new("a/style.css")), "text/css; charset=utf-8");
        assert_eq!(content_type(Path::new("a/board.svg")), "image/svg+xml");
        assert_eq!(content_type(Path::new("a/readme")), "text/plain; charset=utf-8");
    }

    #[test]
    fn bind_auto_yields_a_listenable_port() {
        let (listener, port) = bind_auto().expect("bind");
        assert!(port >= DEFAULT_PORT);
        // The returned listener is live and reports the same port.
        assert_eq!(listener.local_addr().unwrap().port(), port);
    }
}
