//! The shape a shell block keeps in `cached_result`: the executor's
//! response (`exit_code`, `stdout`, `stderr`, `raw`, `duration_ms`,
//! `truncated`, `timed_out`, `format`), plus `running` while output is
//! still streaming in and `cancelled` when the run was stopped. Every
//! reader (DOC card, BLOCKS pane, status, sidebar dot) goes through
//! [`ShellView`].

use httui_core::executor::shell::output::MAX_STREAM_BYTES;
use httui_core::executor::shell::{ShellResponse, ShellStream};
use serde_json::{json, Value};

/// A borrowed reading of a shell `cached_result`; missing fields read as
/// empty, so a partial result renders the same way as a final one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellView<'a> {
    pub exit_code: Option<i64>,
    pub stdout: &'a str,
    pub stderr: &'a str,
    pub raw: &'a str,
    pub duration_ms: Option<u64>,
    pub truncated: bool,
    pub timed_out: bool,
    pub cancelled: bool,
    pub running: bool,
    /// `"json"` or `"text"`.
    pub format: &'a str,
}

impl<'a> ShellView<'a> {
    pub fn of(result: &'a Value) -> Self {
        let text = |key: &str| result.get(key).and_then(Value::as_str).unwrap_or("");
        let flag = |key: &str| result.get(key).and_then(Value::as_bool).unwrap_or(false);
        Self {
            exit_code: result.get("exit_code").and_then(Value::as_i64),
            stdout: text("stdout"),
            stderr: text("stderr"),
            raw: text("raw"),
            duration_ms: result.get("duration_ms").and_then(Value::as_u64),
            truncated: flag("truncated"),
            timed_out: flag("timed_out"),
            cancelled: flag("cancelled"),
            running: flag("running"),
            format: result
                .get("format")
                .and_then(Value::as_str)
                .unwrap_or("text"),
        }
    }

    /// Exited with status 0.
    pub fn succeeded(&self) -> bool {
        self.exit_code == Some(0) && !self.timed_out && !self.cancelled
    }
}

/// The empty result a run starts from; chunks append to it.
pub fn partial() -> Value {
    json!({ "running": true, "stdout": "", "stderr": "", "raw": "" })
}

/// Append a streamed chunk to a partial result, within the executor's
/// per-stream cap.
pub fn append_chunk(result: &mut Value, stream: ShellStream, text: &str) {
    let key = match stream {
        ShellStream::Stdout => "stdout",
        ShellStream::Stderr => "stderr",
    };
    push_capped(result, key, text, MAX_STREAM_BYTES);
    push_capped(result, "raw", text, 2 * MAX_STREAM_BYTES);
}

fn push_capped(result: &mut Value, key: &str, text: &str, cap: usize) {
    let Some(obj) = result.as_object_mut() else {
        return;
    };
    let current = obj
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let room = cap.saturating_sub(current.len());
    let mut end = text.len().min(room);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    obj.insert(key.into(), Value::String(current + &text[..end]));
}

pub fn from_response(response: &ShellResponse) -> Value {
    serde_json::to_value(response).unwrap_or(Value::Null)
}

/// A stopped run keeps what it printed so far.
pub fn mark_cancelled(result: &mut Value) {
    if let Some(obj) = result.as_object_mut() {
        obj.insert("running".into(), Value::Bool(false));
        obj.insert("cancelled".into(), Value::Bool(true));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_partial_result_grows_chunk_by_chunk() {
        let mut r = partial();
        append_chunk(&mut r, ShellStream::Stdout, "out ");
        append_chunk(&mut r, ShellStream::Stderr, "err");
        append_chunk(&mut r, ShellStream::Stdout, "more");
        let v = ShellView::of(&r);
        assert!(v.running);
        assert_eq!(v.stdout, "out more");
        assert_eq!(v.stderr, "err");
        assert_eq!(v.raw, "out errmore");
        assert_eq!(v.exit_code, None);
        assert!(!v.succeeded());
    }

    #[test]
    fn chunks_stop_at_the_cap_on_a_char_boundary() {
        let mut r = json!({ "stdout": "x".repeat(MAX_STREAM_BYTES - 1) });
        push_capped(&mut r, "stdout", "éa", MAX_STREAM_BYTES);
        assert_eq!(ShellView::of(&r).stdout.len(), MAX_STREAM_BYTES - 1);
        let mut not_an_object = Value::Null;
        append_chunk(&mut not_an_object, ShellStream::Stdout, "x");
        assert!(not_an_object.is_null());
    }

    #[test]
    fn a_final_response_reads_back_and_cancelling_keeps_output() {
        let response = ShellResponse {
            exit_code: Some(0),
            stdout: "{\"a\":1}".into(),
            stderr: String::new(),
            raw: "{\"a\":1}".into(),
            duration_ms: 12,
            truncated: false,
            timed_out: false,
            format: "json".into(),
        };
        let r = from_response(&response);
        let v = ShellView::of(&r);
        assert!(v.succeeded());
        assert_eq!((v.format, v.duration_ms), ("json", Some(12)));
        let mut p = partial();
        append_chunk(&mut p, ShellStream::Stdout, "half");
        mark_cancelled(&mut p);
        let v = ShellView::of(&p);
        assert!(v.cancelled && !v.running);
        assert_eq!(v.stdout, "half");
        assert!(!v.succeeded());
    }
}
