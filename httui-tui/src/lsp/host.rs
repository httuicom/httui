//! Server lifecycle: spawn, `initialize`, crash handling with backoff,
//! shutdown.

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::atomic::AtomicU64;
use std::sync::Arc;
use std::time::{Duration, Instant};

use httui_core::lsp::{
    bundled_exe_dir, resolve_lsp_binary, ExitInfo, LspClient, LspCommand, LspError, LspTransport,
    ResponseError, ServerEvent, StderrMode,
};
use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::JoinHandle;

use super::diagnostics::{DiagnosticsStore, Published};
use super::hover::HoverWait;
use super::position::LineIndex;
use super::protocol::{self, Legend};
use super::requests::LspResults;
use super::{Effect, LspEvent, RequestKind, Ticket};
use crate::event::AppEvent;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LspStatus {
    /// Not launched: no event loop to report to (unit tests) or the app
    /// is shutting down.
    Off,
    Starting,
    Ready,
    /// Waiting out the backoff before respawning a crashed server.
    Restarting,
    /// No `httui-lsp` executable to run.
    NotFound,
    /// Gave up: the server keeps crashing or can't be executed.
    Failed(String),
}

/// Respawn policy.
#[derive(Debug, Clone, Copy)]
pub struct Backoff {
    /// Delay before the first respawn; doubles with each crash.
    pub initial: Duration,
    pub max: Duration,
    /// Respawns allowed in a row before giving up.
    pub max_restarts: u32,
    /// A server ready for this long resets the crash count.
    pub stable_after: Duration,
    pub init_timeout: Duration,
}

impl Default for Backoff {
    fn default() -> Self {
        Self {
            initial: Duration::from_millis(500),
            max: Duration::from_secs(30),
            max_restarts: 5,
            stable_after: Duration::from_secs(60),
            init_timeout: Duration::from_secs(10),
        }
    }
}

impl Backoff {
    fn delay(&self, crashes: u32) -> Duration {
        let factor = 1u32 << crashes.saturating_sub(1).min(16);
        self.initial.saturating_mul(factor).min(self.max)
    }
}

/// How to run the server.
#[derive(Debug, Clone)]
pub struct Launch {
    pub command: LspCommand,
    pub root_uri: Option<String>,
    pub backoff: Backoff,
}

impl Launch {
    /// The resolved `httui-lsp` reading the app database at `db`, like
    /// the desktop runs it. stderr is captured: inherited, it would
    /// draw over the terminal UI.
    pub fn for_app(db: &Path, root_uri: Option<String>) -> Self {
        let bin = resolve_lsp_binary(bundled_exe_dir(cfg!(debug_assertions)).as_deref());
        Self {
            command: LspCommand::new(bin)
                .arg("--db")
                .arg(db)
                .stderr(StderrMode::Capture),
            root_uri,
            backoff: Backoff::default(),
        }
    }
}

/// Older texts kept per document, so a reply or a publish stamped with
/// a recent version can still be mapped onto the current text.
pub(super) const TEXT_HISTORY: usize = 8;

/// A document the server has open: the version last sent and the text
/// it carried.
#[derive(Debug, Clone)]
pub struct OpenDoc {
    pub version: i32,
    pub index: LineIndex,
    /// The texts of the versions before, newest first.
    pub(super) previous: VecDeque<(i32, LineIndex)>,
}

/// `App.lsp`.
pub struct LspHost {
    launch: Option<Launch>,
    events: Option<UnboundedSender<AppEvent>>,
    status: LspStatus,
    generation: u64,
    client: Option<LspClient>,
    legend: Legend,
    pub(super) docs: HashMap<String, OpenDoc>,
    pub(super) next_version: i32,
    pub(super) diagnostics: DiagnosticsStore,
    pub(super) results: LspResults,
    pub(super) next_ticket: Ticket,
    pub(super) inflight: HashMap<(RequestKind, String), (Ticket, JoinHandle<()>)>,
    pub(super) hover_wait: Option<HoverWait>,
    /// Per document, the version whose tokens were last asked for.
    pub(super) tokens_asked: HashMap<String, i32>,
    /// Per BLOCKS document, the char offset of its block's alias in the
    /// synced text, and the version references were last asked for.
    pub(super) reference_anchors: HashMap<String, usize>,
    pub(super) references_asked: HashMap<String, super::requests::ReferencesAsked>,
    /// Bumped by every `httui/refresh` sent; `refreshes_seen` is the
    /// count the token requests last caught up with.
    pub(super) refreshes: Arc<AtomicU64>,
    pub(super) refreshes_seen: u64,
    crashes: u32,
    ready_since: Option<Instant>,
    respawn_at: Option<Instant>,
}

impl Default for LspHost {
    fn default() -> Self {
        Self {
            launch: None,
            events: None,
            status: LspStatus::Off,
            generation: 0,
            client: None,
            legend: Legend::default(),
            docs: HashMap::new(),
            next_version: 0,
            diagnostics: DiagnosticsStore::default(),
            results: LspResults::default(),
            next_ticket: 0,
            inflight: HashMap::new(),
            hover_wait: None,
            tokens_asked: HashMap::new(),
            reference_anchors: HashMap::new(),
            references_asked: HashMap::new(),
            refreshes: Arc::new(AtomicU64::new(0)),
            refreshes_seen: 0,
            crashes: 0,
            ready_since: None,
            respawn_at: None,
        }
    }
}

impl LspHost {
    /// Launch the server and report its traffic to `events`. Must run
    /// inside the Tokio runtime.
    pub(crate) fn start(&mut self, launch: Launch, events: UnboundedSender<AppEvent>) -> Effect {
        self.launch = Some(launch);
        self.events = Some(events);
        self.crashes = 0;
        self.spawn()
    }

    pub fn status(&self) -> &LspStatus {
        &self.status
    }

    pub fn is_ready(&self) -> bool {
        self.status == LspStatus::Ready
    }

    /// Bumped on every spawn.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn legend(&self) -> &Legend {
        &self.legend
    }

    pub fn diagnostics(&self) -> &DiagnosticsStore {
        &self.diagnostics
    }

    pub fn doc(&self, uri: &str) -> Option<&OpenDoc> {
        self.docs.get(uri)
    }

    /// The text `uri` had at `version`: the current one or one of the
    /// last [`TEXT_HISTORY`] before it.
    pub fn text_at(&self, uri: &str, version: i32) -> Option<&LineIndex> {
        let doc = self.docs.get(uri)?;
        if doc.version == version {
            return Some(&doc.index);
        }
        doc.previous
            .iter()
            .find(|(v, _)| *v == version)
            .map(|(_, index)| index)
    }

    pub fn results(&self) -> &LspResults {
        &self.results
    }

    pub(super) fn ready_client(&self) -> Option<&LspClient> {
        self.client.as_ref().filter(|_| self.is_ready())
    }

    pub(super) fn event_sender(&self) -> Option<&UnboundedSender<AppEvent>> {
        self.events.as_ref()
    }

    fn spawn(&mut self) -> Effect {
        let (Some(launch), Some(events)) = (self.launch.as_ref(), self.events.as_ref()) else {
            return Effect::None;
        };
        self.generation += 1;
        let generation = self.generation;
        let transport = match LspTransport::spawn(&launch.command) {
            Ok(transport) => transport,
            Err(LspError::Spawn { source, .. })
                if source.kind() == std::io::ErrorKind::NotFound =>
            {
                tracing::info!("httui-lsp not found; language features disabled");
                self.status = LspStatus::NotFound;
                return Effect::None;
            }
            Err(err) => {
                // Retrying can't fix a binary that can't be executed.
                let reason = err.to_string();
                self.status = LspStatus::Failed(reason.clone());
                return Effect::GaveUp(format!("language server unavailable: {reason}"));
            }
        };
        let (client, mut server_events) = LspClient::new(transport);
        let tx = events.clone();
        tokio::spawn(async move {
            while let Some(event) = server_events.recv().await {
                let event = AppEvent::Lsp(LspEvent::Server { generation, event });
                if tx.send(event).is_err() {
                    break;
                }
            }
        });
        let init = client.clone();
        let tx = events.clone();
        let params = protocol::initialize_params(launch.root_uri.as_deref());
        let timeout = launch.backoff.init_timeout;
        tokio::spawn(async move {
            let outcome =
                match tokio::time::timeout(timeout, init.request("initialize", params)).await {
                    Ok(reply) => reply.map_err(|e| e.to_string()),
                    Err(_) => Err("initialize timed out".to_string()),
                };
            let _ = tx.send(AppEvent::Lsp(LspEvent::Initialized {
                generation,
                outcome,
            }));
        });
        self.client = Some(client);
        self.status = LspStatus::Starting;
        Effect::None
    }

    /// Fold one event in; the caller acts on the returned [`Effect`].
    pub(crate) fn handle(&mut self, event: LspEvent) -> Effect {
        match event {
            LspEvent::Initialized {
                generation,
                outcome,
            } => self.on_initialized(generation, outcome),
            LspEvent::Server { generation, event } if generation == self.generation => {
                self.on_server_event(event)
            }
            LspEvent::Server { .. } => Effect::None,
            LspEvent::Reply(reply) => {
                self.on_reply(reply);
                Effect::None
            }
        }
    }

    fn on_initialized(&mut self, generation: u64, outcome: Result<Value, String>) -> Effect {
        if generation != self.generation || self.status != LspStatus::Starting {
            return Effect::None;
        }
        let Some(client) = self.client.clone() else {
            return Effect::None;
        };
        match outcome {
            Ok(result) => {
                self.legend = Legend::from_initialize(&result);
                let _ = client.notify("initialized", json!({}));
                self.status = LspStatus::Ready;
                self.ready_since = Some(Instant::now());
                Effect::Ready
            }
            Err(reason) => {
                client.sender().kill();
                self.on_crash(format!("initialize failed: {reason}"))
            }
        }
    }

    fn on_server_event(&mut self, event: ServerEvent) -> Effect {
        match event {
            ServerEvent::Notification { method, params } => {
                self.on_notification(&method, params);
                Effect::None
            }
            ServerEvent::Request { id, method, params } => {
                if let Some(client) = self.client.as_ref() {
                    let _ = client.respond(id, answer_server_request(&method, &params));
                }
                Effect::None
            }
            ServerEvent::Error(err) => {
                tracing::warn!("httui-lsp: {err}");
                Effect::None
            }
            ServerEvent::Exit(info) if self.client.is_some() => self.on_crash(describe_exit(&info)),
            ServerEvent::Exit(_) => Effect::None,
        }
    }

    fn on_notification(&mut self, method: &str, params: Value) {
        match method {
            "textDocument/publishDiagnostics" => {
                let Some(published) = Published::parse(params) else {
                    return;
                };
                // A publish for a document closed in the meantime is stale.
                let Some(doc) = self.docs.get(&published.uri) else {
                    return;
                };
                // An unstamped publish is taken to describe the latest
                // text sent; one already in flight when an edit went out
                // is off by a version until the next publish replaces it.
                let version = published.version.or(Some(doc.version));
                self.diagnostics
                    .publish(published.uri, version, published.diagnostics);
            }
            "window/logMessage" | "window/showMessage" => {
                tracing::debug!("httui-lsp: {}", params["message"]);
            }
            _ => {}
        }
    }

    /// The current server is gone (or unusable): drop its state and
    /// either schedule a respawn or give up.
    fn on_crash(&mut self, reason: String) -> Effect {
        tracing::warn!("httui-lsp stopped: {reason}");
        self.client = None;
        self.forget_documents();
        let stable = self
            .ready_since
            .take()
            .zip(self.launch.as_ref())
            .is_some_and(|(since, l)| since.elapsed() >= l.backoff.stable_after);
        if stable {
            self.crashes = 0;
        }
        self.crashes += 1;
        let Some(backoff) = self.launch.as_ref().map(|l| l.backoff) else {
            self.status = LspStatus::Off;
            return Effect::None;
        };
        if self.crashes > backoff.max_restarts {
            self.status = LspStatus::Failed(reason.clone());
            self.respawn_at = None;
            return Effect::GaveUp(format!("language server keeps crashing: {reason}"));
        }
        self.status = LspStatus::Restarting;
        self.respawn_at = Some(Instant::now() + backoff.delay(self.crashes));
        Effect::None
    }

    fn forget_documents(&mut self) {
        self.docs.clear();
        self.diagnostics.clear();
        self.results = LspResults::default();
        self.tokens_asked.clear();
        self.reference_anchors.clear();
        self.references_asked.clear();
        for (_, (_, task)) in self.inflight.drain() {
            task.abort();
        }
    }

    /// Respawn once the backoff has elapsed.
    pub(crate) fn on_tick(&mut self) -> Effect {
        match self.respawn_at {
            Some(at) if Instant::now() >= at => {
                self.respawn_at = None;
                self.spawn()
            }
            _ => Effect::None,
        }
    }

    /// The spec's `shutdown` / `exit` handshake, killing the server if
    /// it lingers. No respawn afterwards.
    pub async fn shutdown(&mut self, grace: Duration) {
        self.launch = None;
        self.respawn_at = None;
        self.status = LspStatus::Off;
        self.forget_documents();
        if let Some(client) = self.client.take() {
            client.shutdown(grace).await;
        }
    }
}

/// Requests the server may send: acknowledge the harmless ones, refuse
/// the rest.
fn answer_server_request(method: &str, params: &Value) -> Result<Value, ResponseError> {
    match method {
        "workspace/configuration" => {
            let n = params["items"].as_array().map_or(0, Vec::len);
            Ok(Value::Array(vec![Value::Null; n]))
        }
        "client/registerCapability"
        | "client/unregisterCapability"
        | "window/workDoneProgress/create"
        | "workspace/semanticTokens/refresh"
        | "workspace/diagnostic/refresh" => Ok(Value::Null),
        _ => Err(ResponseError::new(ResponseError::METHOD_NOT_FOUND, method)),
    }
}

fn describe_exit(info: &ExitInfo) -> String {
    let status = match info.status.and_then(|s| s.code()) {
        Some(code) => format!("exited with code {code}"),
        None => "was killed".to_string(),
    };
    match info.stderr_tail.iter().rev().find(|l| !l.trim().is_empty()) {
        Some(line) => format!("httui-lsp {status}: {}", line.trim()),
        None => format!("httui-lsp {status}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_up_to_the_cap() {
        let b = Backoff {
            initial: Duration::from_millis(100),
            max: Duration::from_millis(350),
            ..Backoff::default()
        };
        assert_eq!(b.delay(1), Duration::from_millis(100));
        assert_eq!(b.delay(2), Duration::from_millis(200));
        assert_eq!(b.delay(3), Duration::from_millis(350));
        assert_eq!(b.delay(40), Duration::from_millis(350));
    }

    #[test]
    fn server_requests_get_harmless_answers_or_method_not_found() {
        let config = answer_server_request(
            "workspace/configuration",
            &json!({"items": [{"section": "a"}, {"section": "b"}]}),
        );
        assert_eq!(config.unwrap(), json!([null, null]));
        assert_eq!(
            answer_server_request("client/registerCapability", &Value::Null).unwrap(),
            Value::Null
        );
        let err = answer_server_request("workspace/applyEdit", &Value::Null).unwrap_err();
        assert_eq!(err.code, ResponseError::METHOD_NOT_FOUND);
    }

    #[cfg(unix)]
    #[test]
    fn exits_are_described_with_code_and_last_stderr_line() {
        use std::os::unix::process::ExitStatusExt;
        let info = ExitInfo {
            status: Some(std::process::ExitStatus::from_raw(3 << 8)),
            stderr_tail: vec!["Fatal error: boom".into(), "  ".into()],
        };
        assert_eq!(
            describe_exit(&info),
            "httui-lsp exited with code 3: Fatal error: boom"
        );
        let killed = ExitInfo {
            status: Some(std::process::ExitStatus::from_raw(9)),
            stderr_tail: Vec::new(),
        };
        assert_eq!(describe_exit(&killed), "httui-lsp was killed");
    }

    #[test]
    fn launch_for_app_passes_the_database_and_captures_stderr() {
        let launch = Launch::for_app(Path::new("/data/notes.db"), Some("file:///v".into()));
        assert_eq!(launch.command.args, ["--db", "/data/notes.db"]);
        assert_eq!(launch.command.stderr, StderrMode::Capture);
        assert_eq!(launch.root_uri.as_deref(), Some("file:///v"));
    }

    #[test]
    fn an_unlaunched_host_stays_off() {
        let mut host = LspHost::default();
        assert_eq!(host.status(), &LspStatus::Off);
        assert_eq!(host.on_tick(), Effect::None);
        assert_eq!(host.generation(), 0);
        assert!(host.legend().token_types.is_empty());
        assert!(host.doc("u").is_none());
        assert!(host.results().completion.is_none());
    }
}
