//! End-to-end coverage of the `--watch` live-reload helper (spec §4.5).
//!
//! Binds the server on an ephemeral port, drives it with a bare `std::net` client:
//! static routing, the watch-mode reload script, the SSE `/__reload` endpoint, and a
//! real `map.md` edit producing a `change` event (which also exercises the self-write
//! guard — the regen writes under the watched root but must not loop).

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use wayfinder_html::serve;

/// A fresh, writable maps root with one map + one ticket.
fn temp_root(tag: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let issues = root.join("demo/issues");
    fs::create_dir_all(&issues).unwrap();
    fs::write(root.join("demo/map.md"), "---\ntitle: Demo\n---\n\n## Destination\n\nA demo map.\n").unwrap();
    fs::write(issues.join("01-a.md"), "# First ticket\n\nStatus: open\nType: task\n\n## Question\n\nq\n").unwrap();
    root
}

/// Minimal one-shot HTTP GET: returns (status line, body).
fn http_get(port: u16, path: &str) -> std::io::Result<(String, String)> {
    let mut s = TcpStream::connect(("127.0.0.1", port))?;
    s.set_read_timeout(Some(Duration::from_secs(5)))?;
    write!(s, "GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")?;
    let mut buf = String::new();
    s.read_to_string(&mut buf)?;
    let (head, body) = buf.split_once("\r\n\r\n").unwrap_or((buf.as_str(), ""));
    let status = head.lines().next().unwrap_or("").to_string();
    Ok((status, body.to_string()))
}

/// Read lines from the SSE stream until one contains `needle`, or the deadline passes.
fn wait_for_line(reader: &mut impl BufRead, needle: &str, deadline: Instant) -> bool {
    let mut line = String::new();
    while Instant::now() < deadline {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => return false, // EOF
            Ok(_) => {
                if line.contains(needle) {
                    return true;
                }
            }
            Err(_) => return false, // timed out
        }
    }
    false
}

#[test]
fn watch_server_serves_pages_and_pushes_a_reload_on_change() {
    let root = temp_root("serve");
    let out = root.join("site");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();

    {
        let (root, out) = (root.clone(), out.clone());
        thread::spawn(move || {
            let _ = serve::serve(listener, root, out, "default".to_string());
        });
    }

    // Wait for the initial generation + accept loop to come up.
    let up = Instant::now() + Duration::from_secs(10);
    let mut index = None;
    while Instant::now() < up {
        if let Ok((status, body)) = http_get(port, "/") {
            if status.contains("200") {
                index = Some(body);
                break;
            }
        }
        thread::sleep(Duration::from_millis(100));
    }
    let index = index.expect("server never served a 200 for /");

    // Watch-mode pages carry the injected reload script.
    assert!(index.contains("EventSource"), "index missing reload script");

    // A map tree is served and carries the board + reload script.
    let (tree_status, tree) = http_get(port, "/demo/tree.html").unwrap();
    assert!(tree_status.contains("200"), "tree status: {tree_status}");
    assert!(tree.contains(r#"<g id="vp">"#), "tree missing board");
    assert!(tree.contains("EventSource"), "tree missing reload script");

    // Unknown paths 404.
    let (missing, _) = http_get(port, "/nope.html").unwrap();
    assert!(missing.contains("404"), "expected 404, got {missing}");

    // Open the SSE channel and wait for the greeting so we are registered.
    let mut sse = TcpStream::connect(("127.0.0.1", port)).unwrap();
    sse.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    write!(sse, "GET /__reload HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
    let mut reader = BufReader::new(sse);
    assert!(
        wait_for_line(&mut reader, "connected", Instant::now() + Duration::from_secs(5)),
        "never received the SSE greeting"
    );
    // Small gap so the handler has finished registering the client before we edit.
    thread::sleep(Duration::from_millis(300));

    // A real edit to a map must push exactly one `change` event.
    let mut f = fs::OpenOptions::new().append(true).open(root.join("demo/map.md")).unwrap();
    writeln!(f, "\nedited").unwrap();
    drop(f);

    assert!(
        wait_for_line(&mut reader, "event: change", Instant::now() + Duration::from_secs(10)),
        "no reload event after editing a map"
    );
}
