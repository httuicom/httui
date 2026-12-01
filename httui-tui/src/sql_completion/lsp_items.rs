//! `httui-lsp` completion items as popup rows, filtered and ranked
//! against the word typed at the cursor. The server answers with every
//! candidate for the slot; choosing among them happens here.

use std::cmp::Ordering;

use super::matching::{self, Rank};
use super::{CompletionItem, CompletionKind};
use crate::lsp::CompletionItem as LspItem;

// `CompletionItemKind` values the server emits.
const FUNCTION: u32 = 3;
const FIELD: u32 = 5;
const VARIABLE: u32 = 6;
const CLASS: u32 = 7;
const MODULE: u32 = 9;
const KEYWORD: u32 = 14;
const FILE: u32 = 17;
const FOLDER: u32 = 19;
const CONSTANT: u32 = 21;

/// Popup category of an LSP `CompletionItemKind`. Tables come as
/// classes, columns and ref fields as fields, schemas as modules,
/// aliases as variables, environment variables as constants, and the
/// vault's folders and notes of a ref's note path as folders and files.
pub fn kind_of(kind: Option<u32>) -> CompletionKind {
    match kind {
        Some(KEYWORD) => CompletionKind::Keyword,
        Some(FUNCTION) => CompletionKind::Function,
        Some(CLASS) => CompletionKind::Table,
        Some(FIELD) => CompletionKind::Column,
        Some(MODULE) => CompletionKind::Schema,
        Some(VARIABLE | CONSTANT) => CompletionKind::Reference,
        Some(FOLDER) => CompletionKind::Folder,
        Some(FILE) => CompletionKind::Note,
        _ => CompletionKind::Text,
    }
}

/// One popup row per server item. The row's label is what accepting
/// types, so an `insertText` that differs from the label replaces it.
pub fn from_lsp(items: &[LspItem]) -> Vec<CompletionItem> {
    items
        .iter()
        .map(|item| CompletionItem {
            label: item
                .insert_text
                .clone()
                .unwrap_or_else(|| item.label.clone()),
            kind: kind_of(item.kind),
            detail: item.detail.clone(),
        })
        .collect()
}

/// The items matching `prefix`, best match first, then by label (array
/// indices in numeric order), then by kind; a label shows once.
/// Keywords and functions match by prefix only: the fuzzy tiers would
/// flood the popup with unrelated words.
pub fn rank_items(items: &[CompletionItem], prefix: &str) -> Vec<CompletionItem> {
    let mut ranked: Vec<(Rank, &CompletionItem)> = items
        .iter()
        .filter_map(|item| rank_item(prefix, item).map(|rank| (rank, item)))
        .collect();
    ranked.sort_by(|(ra, a), (rb, b)| {
        ra.cmp(rb)
            .then_with(|| label_order(&a.label, &b.label))
            .then_with(|| a.kind.cmp(&b.kind))
    });
    let mut out: Vec<CompletionItem> = ranked.into_iter().map(|(_, item)| item.clone()).collect();
    out.dedup_by(|a, b| a.label == b.label);
    out
}

fn rank_item(prefix: &str, item: &CompletionItem) -> Option<Rank> {
    let rank = matching::rank(prefix, &item.label)?;
    match item.kind {
        CompletionKind::Keyword | CompletionKind::Function if rank != Rank::Prefix => None,
        _ => Some(rank),
    }
}

fn label_order(a: &str, b: &str) -> Ordering {
    match (a.parse::<u64>(), b.parse::<u64>()) {
        (Ok(n), Ok(m)) => n.cmp(&m),
        _ => a.cmp(b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lsp(label: &str, kind: u32, detail: Option<&str>) -> LspItem {
        LspItem {
            label: label.into(),
            kind: Some(kind),
            detail: detail.map(str::to_string),
            insert_text: None,
        }
    }

    fn labels(items: &[CompletionItem]) -> Vec<&str> {
        items.iter().map(|i| i.label.as_str()).collect()
    }

    fn sql_items() -> Vec<CompletionItem> {
        from_lsp(&[
            lsp("SELECT", KEYWORD, None),
            lsp("SET", KEYWORD, None),
            lsp("SUM", FUNCTION, None),
            lsp("reset_tokens", CLASS, None),
            lsp("settings", CLASS, Some("public")),
            lsp("user_settings", CLASS, None),
            lsp("orders", CLASS, None),
            lsp("theme_settings", FIELD, Some("text")),
        ])
    }

    #[test]
    fn server_kinds_map_to_popup_categories() {
        let cases = [
            (Some(KEYWORD), CompletionKind::Keyword),
            (Some(FUNCTION), CompletionKind::Function),
            (Some(CLASS), CompletionKind::Table),
            (Some(FIELD), CompletionKind::Column),
            (Some(MODULE), CompletionKind::Schema),
            (Some(VARIABLE), CompletionKind::Reference),
            (Some(CONSTANT), CompletionKind::Reference),
            (Some(FOLDER), CompletionKind::Folder),
            (Some(FILE), CompletionKind::Note),
            (Some(1), CompletionKind::Text),
            (None, CompletionKind::Text),
        ];
        for (kind, want) in cases {
            assert_eq!(kind_of(kind), want, "{kind:?}");
        }
        assert_eq!(CompletionKind::Schema.label(), "schema");
        assert_eq!(CompletionKind::Folder.label(), "folder");
        assert_eq!(CompletionKind::Note.label(), "note");
        assert_eq!(CompletionKind::Text.label(), "text");
    }

    #[test]
    fn rows_carry_label_kind_and_detail_and_type_the_insert_text() {
        let mut aliased = lsp("req1", VARIABLE, Some("block alias · http"));
        let rows = from_lsp(std::slice::from_ref(&aliased));
        assert_eq!(
            rows,
            [CompletionItem {
                label: "req1".into(),
                kind: CompletionKind::Reference,
                detail: Some("block alias · http".into()),
            }]
        );
        aliased.insert_text = Some("req1.response".into());
        assert_eq!(from_lsp(&[aliased])[0].label, "req1.response");
    }

    #[test]
    fn names_rank_prefix_then_word_then_typo() {
        let items = sql_items();
        assert_eq!(
            labels(&rank_items(&items, "sett")),
            ["settings", "theme_settings", "user_settings"]
        );
        assert_eq!(
            labels(&rank_items(&items, "setitngs")),
            ["settings", "theme_settings", "user_settings"],
            "a swapped pair still matches"
        );
        assert!(rank_items(&items, "zzzz").is_empty());
    }

    #[test]
    fn keywords_and_functions_match_by_prefix_only() {
        let items = sql_items();
        assert_eq!(
            labels(&rank_items(&items, "SE")),
            [
                "SELECT",
                "SET",
                "settings",
                "theme_settings",
                "user_settings",
                "reset_tokens"
            ]
        );
        assert!(rank_items(&items, "um").is_empty(), "SUM needs its prefix");
        let got = rank_items(&items, "elec");
        assert!(!labels(&got).contains(&"SELECT"), "{got:?}");
    }

    #[test]
    fn an_empty_prefix_lists_everything_alphabetically() {
        let got = rank_items(&sql_items(), "");
        assert_eq!(got.len(), 8);
        assert_eq!(got[0].label, "SELECT");
        assert_eq!(got.last().unwrap().label, "user_settings");
    }

    #[test]
    fn a_label_shows_once_keeping_the_first_kind() {
        let items = from_lsp(&[
            lsp("COUNT", FUNCTION, None),
            lsp("COUNT", KEYWORD, None),
            lsp("count", FIELD, None),
        ]);
        let got = rank_items(&items, "co");
        assert_eq!(labels(&got), ["COUNT", "count"]);
        assert_eq!(got[0].kind, CompletionKind::Keyword);
    }

    #[test]
    fn array_indices_sort_numerically() {
        let items = from_lsp(&[
            lsp("10", FIELD, None),
            lsp("9", FIELD, None),
            lsp("1", FIELD, None),
        ]);
        assert_eq!(labels(&rank_items(&items, "")), ["1", "9", "10"]);
    }
}
