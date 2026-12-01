//! httui-lsp sidecar: lazy spawn plus a Content-Length framing bridge
//! between the webview (plain JSON strings over Tauri IPC) and the
//! language server's stdio. The webview cannot speak stdio, so messages
//! cross as `lsp_send` invokes one way and `lsp:message` events the
//! other way.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Mutex;

use httui_core::lsp::{bundled_exe_dir, framing, resolve_lsp_binary, FrameDecoder};
use tauri::{AppHandle, Emitter, Runtime};

struct Running {
    child: Child,
    stdin: ChildStdin,
}

static STATE: Mutex<Option<Running>> = Mutex::new(None);

fn resolve_binary() -> PathBuf {
    resolve_lsp_binary(bundled_exe_dir(cfg!(debug_assertions)).as_deref())
}

/// Forward every complete message to `emit`; returns when the stream
/// ends, breaks or loses framing sync (all of which end the connection).
/// Non-UTF-8 bodies are dropped: the webview only takes strings.
fn pump_frames(mut reader: impl Read, mut emit: impl FnMut(String)) {
    let mut decoder = FrameDecoder::new();
    let mut chunk = [0u8; 8192];
    loop {
        loop {
            match decoder.next_frame() {
                Ok(Some(body)) => {
                    if let Ok(message) = String::from_utf8(body) {
                        emit(message);
                    }
                }
                Ok(None) => break,
                Err(_) => return,
            }
        }
        match reader.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(n) => decoder.push(&chunk[..n]),
        }
    }
}

fn read_loop<R: Runtime>(app: AppHandle<R>, stdout: ChildStdout) {
    pump_frames(stdout, |message| {
        let _ = app.emit("lsp:message", message);
    });
    let _ = app.emit("lsp:exit", ());
}

#[tauri::command]
pub fn lsp_start<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    let mut guard = STATE.lock().unwrap();
    if let Some(running) = guard.as_mut() {
        match running.child.try_wait() {
            Ok(None) => return Ok(()),
            _ => *guard = None,
        }
    }
    let bin = resolve_binary();
    let db = httui_core::paths::default_data_dir()
        .map_err(|e| e.to_string())?
        .join("notes.db");
    let mut child = Command::new(&bin)
        .arg("--db")
        .arg(&db)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("failed to spawn {}: {e}", bin.display()))?;
    let stdin = child.stdin.take().ok_or("language server has no stdin")?;
    let stdout = child.stdout.take().ok_or("language server has no stdout")?;
    std::thread::spawn(move || read_loop(app, stdout));
    *guard = Some(Running { child, stdin });
    Ok(())
}

#[tauri::command]
pub fn lsp_send(message: String) -> Result<(), String> {
    let mut guard = STATE.lock().unwrap();
    let running = guard
        .as_mut()
        .ok_or("language server not running — call lsp_start first")?;
    running
        .stdin
        .write_all(&framing::encode(message.as_bytes()))
        .map_err(|e| e.to_string())?;
    running.stdin.flush().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::sync::mpsc;
    use tauri::Listener;

    fn pump(input: &[u8]) -> Vec<String> {
        let mut out = Vec::new();
        pump_frames(Cursor::new(input.to_vec()), |m| out.push(m));
        out
    }

    #[test]
    fn pump_forwards_each_message() {
        assert_eq!(
            pump(b"Content-Length: 4\r\n\r\nabcdContent-Length: 2\r\n\r\n{}"),
            vec!["abcd".to_string(), "{}".to_string()]
        );
    }

    #[test]
    fn pump_stops_on_missing_header() {
        assert!(pump(b"X-Other: 1\r\n\r\nabcd").is_empty());
    }

    #[test]
    fn pump_drops_a_message_cut_mid_body() {
        assert!(pump(b"Content-Length: 10\r\n\r\nab").is_empty());
    }

    #[test]
    fn pump_skips_non_utf8_bodies() {
        assert_eq!(
            pump(b"Content-Length: 1\r\n\r\n\xffContent-Length: 2\r\n\r\nok"),
            vec!["ok".to_string()]
        );
    }

    #[test]
    fn pump_ends_on_read_error() {
        struct Broken;
        impl Read for Broken {
            fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("pipe closed"))
            }
        }
        let mut out = Vec::new();
        pump_frames(Broken, |m| out.push(m));
        assert!(out.is_empty());
    }

    // HTTUI_LSP_BIN is process-global and cargo runs tests in parallel,
    // so only this test may touch it.
    #[test]
    fn sidecar_round_trip_with_fake_server() {
        // a fake server that echoes framed stdin back to stdout
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("fake-lsp.sh");
        std::fs::write(&script, "#!/bin/sh\nexec cat\n").unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o755);
        std::fs::set_permissions(&script, perms).unwrap();
        std::env::set_var("HTTUI_LSP_BIN", script.to_str().unwrap());
        assert_eq!(resolve_binary(), script);

        let app = tauri::test::mock_app();
        let handle = app.handle().clone();
        let (tx, rx) = mpsc::channel::<String>();
        handle.listen("lsp:message", move |event| {
            let _ = tx.send(event.payload().to_string());
        });

        assert!(lsp_send("early".into()).is_err(), "send before start fails");
        lsp_start(handle.clone()).expect("spawns fake server");
        lsp_start(handle.clone()).expect("second start is a no-op");
        lsp_send("{\"jsonrpc\":\"2.0\"}".into()).expect("send works");

        let echoed = rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("message echoed back through the bridge");
        assert!(echoed.contains("jsonrpc"));

        std::env::remove_var("HTTUI_LSP_BIN");
        let mut guard = STATE.lock().unwrap();
        if let Some(mut running) = guard.take() {
            let _ = running.child.kill();
        }
    }
}
