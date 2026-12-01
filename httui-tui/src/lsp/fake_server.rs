//! A shell-script language server for the host tests. It appends every
//! message body it reads to a log file (one JSON per line, so tests can
//! assert exact payloads) and reacts by method:
//!
//! - `initialize` → a result with a two-type legend (mode `initfail`:
//!   an error reply)
//! - `didOpen` / `didChange` → `publishDiagnostics` for that URI with
//!   one error over line 0, chars 0..4, whose message is `v<version>`.
//!   A change whose text holds `__die__` makes it exit 3 instead; text
//!   holding `__ask__` first sends a `workspace/configuration` request.
//! - completion → the items in [`REF_ITEMS`], or [`SQL_ITEMS`] /
//!   [`FIELD_ITEMS`] / [`PATH_ITEMS`] while the last synced text holds
//!   `__sql__` / `__fields__` / `__paths__`, whatever the position
//!   (like the real server, it leaves filtering by the typed word to
//!   the client)
//! - hover → [`HOVER_MARKDOWN`], or `null` for a URI holding `nohover`
//! - semanticTokens/full → a fixed reply
//! - references → one location in the asked document, over
//!   [`REFERENCE_RANGE`]
//! - rename → edits to the asked document over [`RENAME_RANGES`] with
//!   the asked `newName`, or `null` while the last synced text holds
//!   `__norename__`
//! - `shutdown` → null; `exit` → exit 0
//!
//! Mode `crash` exits 2 before reading anything. Payloads stay ASCII:
//! the script frames them with `${#body}`, a character count.

use std::path::PathBuf;
use std::time::Duration;

use httui_core::lsp::{LspCommand, StderrMode};
use serde_json::Value;
use tempfile::TempDir;

/// Block aliases and environment variables, as after `{{`.
pub(super) const REF_ITEMS: &str = r#"[{"label":"req1","kind":6,"detail":"block alias - http"},{"label":"API_TOKEN","kind":21,"detail":"environment variable"}]"#;
/// SQL keywords, a function, tables, a column and a schema.
pub(super) const SQL_ITEMS: &str = r#"[{"label":"SELECT","kind":14},{"label":"SET","kind":14},{"label":"COUNT","kind":3},{"label":"settings","kind":7,"detail":"public"},{"label":"user_settings","kind":7},{"label":"reset_tokens","kind":7},{"label":"users","kind":7},{"label":"email","kind":5,"detail":"text"},{"label":"public","kind":9}]"#;
/// `(line, start, end)` of the one reference the fake reports.
pub(super) const REFERENCE_RANGE: (u32, u32, u32) = (8, 27, 32);
/// `(line, start, end)` of the edits the fake's rename returns: the
/// alias of a fence on line 0 and a ref to it on line 5.
pub(super) const RENAME_RANGES: [(u32, u32, u32); 2] = [(0, 14, 17), (5, 21, 24)];
/// Typed fields of an alias's result, as after `{{alias.`.
pub(super) const FIELD_ITEMS: &str = r#"[{"label":"status","kind":5,"detail":"number"},{"label":"body","kind":5,"detail":"object"},{"label":"headers","kind":5,"detail":"object"}]"#;
/// A vault folder and a note, as after `{{notes/`: their text ends in
/// `/` to keep the path going.
pub(super) const PATH_ITEMS: &str = r#"[{"label":"api","kind":19,"detail":"folder","insertText":"api/"},{"label":"auth.md","kind":17,"detail":"note","insertText":"auth.md/"}]"#;

const SCRIPT: &str = r##"
log="$1"; mode="$2"
send() { printf 'Content-Length: %s\r\n\r\n%s' "${#1}" "$1"; }
if [ "$mode" = crash ]; then echo 'fatal: crashed on start' >&2; exit 2; fi
items="$REF_ITEMS"
len=0
while IFS= read -r line; do
  line=$(printf '%s' "$line" | tr -d '\r')
  case "$line" in
    [Cc]ontent-[Ll]ength:*) len=$(printf '%s' "${line#*:}" | tr -d ' ') ;;
    '')
      body=$(dd bs=1 count="$len" 2>/dev/null)
      printf '%s\n' "$body" >> "$log"
      id=$(printf '%s' "$body" | sed -nE 's/.*"id":("[^"]*"|[0-9]+).*/\1/p')
      method=$(printf '%s' "$body" | sed -nE 's/.*"method":"([^"]*)".*/\1/p')
      uri=$(printf '%s' "$body" | sed -nE 's/.*"uri":"([^"]*)".*/\1/p')
      version=$(printf '%s' "$body" | sed -nE 's/.*"version":([0-9]+).*/\1/p')
      case "$method" in
        initialize)
          if [ "$mode" = initfail ]; then
            send '{"jsonrpc":"2.0","id":'"$id"',"error":{"code":-32603,"message":"no init"}}'
          else
            send '{"jsonrpc":"2.0","id":'"$id"',"result":{"capabilities":{"semanticTokensProvider":{"full":true,"legend":{"tokenTypes":["httui.alias","keyword"],"tokenModifiers":["unresolved"]}}}}}'
          fi ;;
        textDocument/didOpen|textDocument/didChange)
          case "$body" in
            *__sql__*) items="$SQL_ITEMS" ;;
            *__fields__*) items="$FIELD_ITEMS" ;;
            *__paths__*) items="$PATH_ITEMS" ;;
            *) items="$REF_ITEMS" ;;
          esac
          case "$body" in
            *__norename__*) rename=no ;;
            *) rename=yes ;;
          esac
          case "$body" in
            *__die__*)
              if [ "$method" = textDocument/didChange ]; then
                echo 'fatal: died on request' >&2; exit 3
              fi ;;
            *__ask__*)
              send '{"jsonrpc":"2.0","id":"srv-1","method":"workspace/configuration","params":{"items":[{"section":"httui"}]}}' ;;
          esac
          send '{"jsonrpc":"2.0","method":"textDocument/publishDiagnostics","params":{"uri":"'"$uri"'","diagnostics":[{"range":{"start":{"line":0,"character":0},"end":{"line":0,"character":4}},"severity":1,"source":"httui","message":"v'"$version"'"}]}}' ;;
        textDocument/completion)
          send '{"jsonrpc":"2.0","id":'"$id"',"result":'"$items"'}' ;;
        textDocument/hover)
          case "$uri" in
            *nohover*) send '{"jsonrpc":"2.0","id":'"$id"',"result":null}' ;;
            *) send '{"jsonrpc":"2.0","id":'"$id"',"result":{"contents":{"kind":"markdown","value":__HOVER__}}}' ;;
          esac ;;
        textDocument/semanticTokens/full)
          send '{"jsonrpc":"2.0","id":'"$id"',"result":{"data":[0,0,3,0,1]}}' ;;
        textDocument/references)
          send '{"jsonrpc":"2.0","id":'"$id"',"result":[{"uri":"'"$uri"'","range":{"start":{"line":8,"character":27},"end":{"line":8,"character":32}}}]}' ;;
        textDocument/rename)
          name=$(printf '%s' "$body" | sed -nE 's/.*"newName":"([^"]*)".*/\1/p')
          if [ "$rename" = yes ]; then
            edits=$(printf '%s' "$RENAME_EDITS" | sed "s/__NAME__/$name/g")
            send '{"jsonrpc":"2.0","id":'"$id"',"result":{"changes":{"'"$uri"'":'"$edits"'}}}'
          else
            send '{"jsonrpc":"2.0","id":'"$id"',"result":null}'
          fi ;;
        shutdown)
          send '{"jsonrpc":"2.0","id":'"$id"',"result":null}' ;;
        exit) exit 0 ;;
      esac ;;
  esac
done
"##;

/// Upper bound for any wait in these tests.
pub(super) const WAIT: Duration = Duration::from_secs(15);

/// The hover the fake answers with, shaped like the real server's.
pub(super) const HOVER_MARKDOWN: &str = "**req1.response.body** \u{2014} object\n\n\
    - `id`: number\n- `name`: string\n\n\
    last value: `{\"id\":42}`\n\n\
    ```json\n{\"id\": 42}\n```\n\n\
    _inferred from the last successful run_";

/// The rename edits over [`RENAME_RANGES`], `__NAME__` standing for
/// the asked name.
fn rename_edits() -> String {
    let edits: Vec<String> = RENAME_RANGES
        .iter()
        .map(|(line, start, end)| {
            format!(
                r#"{{"range":{{"start":{{"line":{line},"character":{start}}},"end":{{"line":{line},"character":{end}}}}},"newText":"__NAME__"}}"#
            )
        })
        .collect();
    format!("[{}]", edits.join(","))
}

/// `text` as a JSON string literal of ASCII only: the script frames
/// replies with `${#body}`, which counts characters, not bytes, under a
/// UTF-8 locale.
fn ascii_json(text: &str) -> String {
    let mut out = String::new();
    for ch in serde_json::to_string(text).unwrap().chars() {
        if ch.is_ascii() {
            out.push(ch);
        } else {
            for unit in ch.encode_utf16(&mut [0; 2]) {
                out.push_str(&format!("\\u{unit:04x}"));
            }
        }
    }
    out
}

pub(super) struct FakeServer {
    // Keeps the script and the log on disk for the server's lifetime.
    dir: TempDir,
}

impl FakeServer {
    pub(super) fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let script = SCRIPT.replace("__HOVER__", &ascii_json(HOVER_MARKDOWN));
        let rename_edits = rename_edits();
        let script = format!(
            "REF_ITEMS='{REF_ITEMS}'\nSQL_ITEMS='{SQL_ITEMS}'\nFIELD_ITEMS='{FIELD_ITEMS}'\n\
             PATH_ITEMS='{PATH_ITEMS}'\nRENAME_EDITS='{rename_edits}'\nrename=yes\n{script}"
        );
        std::fs::write(dir.path().join("fake-lsp.sh"), script).unwrap();
        Self { dir }
    }

    fn log_path(&self) -> PathBuf {
        self.dir.path().join("received.log")
    }

    /// Run through `sh` rather than exec'ing the script: exec'ing a file
    /// just written races with concurrent test forks (ETXTBSY).
    pub(super) fn command(&self, mode: &str) -> LspCommand {
        LspCommand::new("/bin/sh")
            .arg(self.dir.path().join("fake-lsp.sh"))
            .arg(self.log_path())
            .arg(mode)
            .stderr(StderrMode::Capture)
    }

    /// Every message the server (and any respawned one) has read.
    pub(super) fn received(&self) -> Vec<Value> {
        std::fs::read_to_string(self.log_path())
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect()
    }

    /// Messages with `method`, in arrival order.
    pub(super) fn received_method(&self, method: &str) -> Vec<Value> {
        self.received()
            .into_iter()
            .filter(|m| m["method"] == method)
            .collect()
    }

    /// Poll the log until `done` holds for the messages read so far.
    pub(super) async fn wait_for(&self, done: impl Fn(&[Value]) -> bool) -> Vec<Value> {
        let deadline = tokio::time::Instant::now() + WAIT;
        loop {
            let got = self.received();
            if done(&got) {
                return got;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "fake server never saw the expected messages: {got:#?}"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}
