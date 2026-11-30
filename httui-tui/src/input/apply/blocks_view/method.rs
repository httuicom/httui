//! `m` / `M` in BLOCKS NAV: step an HTTP block's method forward / back.
//! The change goes into the pane's draft, like a header toggle: a run
//! uses it right away and `Ctrl-S` saves it.

use super::*;

const METHODS: &[&str] = &["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];

pub(crate) fn cycle_method(app: &mut App, delta: i32) {
    let is_http = crate::app::selected_block_segment(app).is_some_and(|(_, t)| t == "http");
    if !is_http {
        return;
    }
    if app.active_pane().is_some_and(|p| p.block_draft.is_none()) && !hydrate_draft(app) {
        return;
    }
    let Some(params) = app
        .active_pane_mut()
        .and_then(|p| p.block_draft.as_mut())
        .and_then(|d| d.block.params.as_object_mut())
    else {
        return;
    };
    let current = params
        .get("method")
        .and_then(|v| v.as_str())
        .unwrap_or("GET")
        .to_ascii_uppercase();
    params.insert("method".into(), step(&current, delta).into());
}

/// The method `delta` places away, wrapping; an unknown one restarts at GET.
fn step(current: &str, delta: i32) -> &'static str {
    match METHODS.iter().position(|m| *m == current) {
        Some(i) => METHODS[(i as i32 + delta).rem_euclid(METHODS.len() as i32) as usize],
        None => METHODS[0],
    }
}

#[cfg(test)]
mod tests {
    use super::step;

    #[test]
    fn steps_wrap_both_ways() {
        assert_eq!(step("GET", 1), "POST");
        assert_eq!(step("OPTIONS", 1), "GET");
        assert_eq!(step("GET", -1), "OPTIONS");
        assert_eq!(step("DELETE", -2), "PUT");
        assert_eq!(step("BREW", 1), "GET");
    }
}
