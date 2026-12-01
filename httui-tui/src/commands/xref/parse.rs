//! `{{notes/api/auth.md/login.response.body.token}}`: a ref whose head
//! names a note of the vault and one of its aliased blocks. The last
//! `.md/` splits note from alias — aliases never hold a `/` — so a plain
//! ref with a field named `md` (`{{req.response.md}}`) stays plain.

use std::path::{Component, Path};

use crate::commands::db::PREV_ALIAS;

/// A ref into another note, borrowed from the ref text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CrossRef<'a> {
    /// Vault-relative path of the note, `.md` included.
    pub note: &'a str,
    pub alias: &'a str,
    /// The dotted path after the alias; empty for a bare `note/alias`.
    pub path: Vec<&'a str>,
}

impl CrossRef<'_> {
    /// `notes/api/auth.md/login`: how errors and cycles name the target.
    pub fn head(&self) -> String {
        format!("{}/{}", self.note, self.alias)
    }

    pub fn note_path(&self) -> &Path {
        Path::new(self.note)
    }

    /// The same ref written as a local one: `{{login.response.token}}`.
    pub fn as_local(&self) -> String {
        let mut parts = vec![self.alias];
        parts.extend(&self.path);
        format!("{{{{{}}}}}", parts.join("."))
    }

    /// The error for a ref that names the note it is written in.
    pub fn self_reference(&self) -> String {
        format!(
            "`{}` points to this note — write `{}`",
            self.note,
            self.as_local()
        )
    }
}

/// `None` when `inner` (the text between `{{` and `}}`) names no note;
/// `Some(Err)` when it does but can't be followed.
pub(crate) fn parse(inner: &str) -> Option<Result<CrossRef<'_>, String>> {
    let inner = inner.trim();
    let split = inner.rfind(".md/")?;
    let note = inner[..split + 3].trim();
    let mut parts = inner[split + 4..].split('.').map(str::trim);
    let alias = parts.next().unwrap_or_default();
    let path: Vec<&str> = parts.collect();
    Some(check(note, alias).map(|()| CrossRef { note, alias, path }))
}

fn check(note: &str, alias: &str) -> Result<(), String> {
    if note == ".md" || note.ends_with("/.md") {
        return Err(format!("`{note}` names no note"));
    }
    let path = Path::new(note);
    if path.is_absolute()
        || path
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::Prefix(_)))
    {
        return Err(format!("`{note}` must be a path inside the vault"));
    }
    if alias.is_empty() {
        return Err(format!("`{note}/` names no block — add its alias"));
    }
    if alias == PREV_ALIAS {
        return Err("`$prev` takes no note path".into());
    }
    if alias.contains('/') {
        return Err(format!("`{alias}` is not a block alias"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(inner: &str) -> CrossRef<'_> {
        parse(inner).expect("a cross ref").expect("valid")
    }

    fn err(inner: &str) -> String {
        parse(inner).expect("a cross ref").expect_err("invalid")
    }

    #[test]
    fn the_last_md_slash_splits_note_from_alias() {
        let r = ok("notes/api/auth.md/login.response.body.token");
        assert_eq!(r.note, "notes/api/auth.md");
        assert_eq!(r.alias, "login");
        assert_eq!(r.path, vec!["response", "body", "token"]);
        assert_eq!(r.head(), "notes/api/auth.md/login");
        assert_eq!(r.note_path(), Path::new("notes/api/auth.md"));

        let root = ok(" auth.md/login.response.status ");
        assert_eq!((root.note, root.alias), ("auth.md", "login"));

        let dotted_dir = ok("a.md/b.md/build.stdout");
        assert_eq!((dotted_dir.note, dotted_dir.alias), ("a.md/b.md", "build"));

        let bare = ok("ops.md/build");
        assert!(bare.path.is_empty());
    }

    #[test]
    fn refs_without_a_note_path_stay_plain() {
        for inner in ["req.response.md", "TOKEN", "$prev.body", "a.md", "x.mdx/y"] {
            assert!(parse(inner).is_none(), "{inner}");
        }
    }

    #[test]
    fn the_local_spelling_drops_the_note() {
        assert_eq!(
            ok("a.md/login.response.token").as_local(),
            "{{login.response.token}}"
        );
        assert_eq!(ok("a.md/login").as_local(), "{{login}}");
        assert_eq!(
            ok("a.md/login.status").self_reference(),
            "`a.md` points to this note — write `{{login.status}}`"
        );
    }

    #[test]
    fn malformed_note_refs_say_why() {
        assert_eq!(err(".md/x.y"), "`.md` names no note");
        assert_eq!(err("notes/.md/x"), "`notes/.md` names no note");
        assert_eq!(
            err("/etc/a.md/x.y"),
            "`/etc/a.md` must be a path inside the vault"
        );
        assert_eq!(
            err("../a.md/x"),
            "`../a.md` must be a path inside the vault"
        );
        assert_eq!(err("a.md/"), "`a.md/` names no block — add its alias");
        assert_eq!(err("a.md/.x"), "`a.md/` names no block — add its alias");
        assert_eq!(err("a.md/$prev.body"), "`$prev` takes no note path");
        assert_eq!(err("a.md/x/y.z"), "`x/y` is not a block alias");
    }
}
