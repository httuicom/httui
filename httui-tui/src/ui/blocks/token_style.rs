//! Theme styles for what `httui-lsp` reports about block source: the
//! semantic token kinds and modifiers of its legend, and diagnostics.

use ratatui::style::{Modifier, Style};

use crate::lsp::Severity;
use crate::ui::palette;

/// Style of one token. `text` is the token's source text, which picks
/// the color of an HTTP method. Kinds without a color (SQL identifiers,
/// kinds outside the legend) stay unstyled.
pub(crate) fn token_style(token_type: &str, modifiers: &[String], text: &str) -> Style {
    let fg = |c| Style::default().fg(c);
    let mut style = match token_type {
        // JSON literals read as keywords, like the response body viewer.
        "keyword" | "boolean" | "httui.sql_keyword" | "httui.fence_lang" => {
            fg(palette::syntax_keyword()).add_modifier(Modifier::BOLD)
        }
        "string" | "httui.sql_string" | "httui.http_header_value" => fg(palette::syntax_string()),
        "number" | "httui.sql_number" => fg(palette::syntax_number()),
        "comment" | "httui.sql_comment" => fg(palette::muted()).add_modifier(Modifier::ITALIC),
        "function" => fg(palette::syntax_function()),
        "variable" | "httui.alias" | "httui.env_var" => {
            fg(palette::syntax_variable()).add_modifier(Modifier::BOLD)
        }
        "property" | "httui.ref_path" | "httui.http_header_name" => fg(palette::syntax_property()),
        // The note a cross-note ref reads from, underlined like a link.
        "httui.note" => fg(palette::syntax_string()).add_modifier(Modifier::UNDERLINED),
        "type" | "namespace" => fg(palette::syntax_type()),
        "parameter" | "httui.fence_info" => fg(palette::secondary()),
        "operator" | "punctuation" | "delimiter" => fg(palette::muted()),
        "httui.http_method" => {
            fg(super::http_panel::method_color(text)).add_modifier(Modifier::BOLD)
        }
        _ => Style::default(),
    };
    for modifier in modifiers {
        style = match modifier.as_str() {
            "declaration" | "definition" => style.add_modifier(Modifier::BOLD),
            "deprecated" => style.add_modifier(Modifier::CROSSED_OUT),
            "secret" => style.fg(palette::amber()),
            _ => style,
        };
    }
    // Last, so it wins over `secret`: a ref that resolves nowhere
    // matters more than what kind of name it is.
    if modifiers.iter().any(|m| m == "unresolved") {
        style = style.fg(palette::error());
    }
    style
}

/// Underline over a diagnostic's range, colored by severity.
pub(crate) fn diagnostic_style(severity: Severity) -> Style {
    let color = match severity {
        Severity::Error => palette::error(),
        Severity::Warning => palette::amber(),
        Severity::Information => palette::accent(),
        Severity::Hint => palette::muted(),
    };
    Style::default()
        .add_modifier(Modifier::UNDERLINED)
        .underline_color(color)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mods(names: &[&str]) -> Vec<String> {
        names.iter().map(|m| m.to_string()).collect()
    }

    #[test]
    fn each_kind_maps_to_its_palette_role() {
        let cases = [
            ("httui.sql_keyword", palette::syntax_keyword()),
            ("httui.fence_lang", palette::syntax_keyword()),
            ("httui.sql_string", palette::syntax_string()),
            ("httui.http_header_value", palette::syntax_string()),
            ("httui.sql_number", palette::syntax_number()),
            ("boolean", palette::syntax_keyword()),
            ("httui.sql_comment", palette::muted()),
            ("function", palette::syntax_function()),
            ("httui.alias", palette::syntax_variable()),
            ("httui.env_var", palette::syntax_variable()),
            ("httui.ref_path", palette::syntax_property()),
            ("httui.http_header_name", palette::syntax_property()),
            ("namespace", palette::syntax_type()),
            ("httui.fence_info", palette::secondary()),
            ("punctuation", palette::muted()),
        ];
        for (kind, color) in cases {
            assert_eq!(token_style(kind, &[], "x").fg, Some(color), "{kind}");
        }
        assert_eq!(
            token_style("httui.sql_identifier", &[], "t"),
            Style::default()
        );
        assert_eq!(token_style("", &[], "t"), Style::default());
    }

    #[test]
    fn a_cross_note_path_reads_as_a_link() {
        let note = token_style("httui.note", &[], "notes/api/auth.md");
        assert_eq!(note.fg, Some(palette::syntax_string()));
        assert!(note.add_modifier.contains(Modifier::UNDERLINED));
        let missing = token_style("httui.note", &mods(&["unresolved"]), "gone.md");
        assert_eq!(missing.fg, Some(palette::error()));
    }

    #[test]
    fn http_methods_take_their_verb_color() {
        let get = token_style("httui.http_method", &[], "GET");
        let delete = token_style("httui.http_method", &[], "DELETE");
        assert_eq!(get.fg, Some(super::super::http_panel::method_color("GET")));
        assert_ne!(get.fg, delete.fg);
        assert!(get.add_modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn modifiers_stack_and_unresolved_wins() {
        let secret = token_style("httui.env_var", &mods(&["secret"]), "K");
        assert_eq!(secret.fg, Some(palette::amber()));
        let missing = token_style("httui.alias", &mods(&["unresolved", "secret"]), "a");
        assert_eq!(missing.fg, Some(palette::error()));
        let decl = token_style("httui.fence_info", &mods(&["declaration"]), "a");
        assert!(decl.add_modifier.contains(Modifier::BOLD));
        let old = token_style("function", &mods(&["deprecated", "inferred"]), "f");
        assert!(old.add_modifier.contains(Modifier::CROSSED_OUT));
    }

    #[test]
    fn diagnostics_underline_in_their_severity_color() {
        for (sev, color) in [
            (Severity::Error, palette::error()),
            (Severity::Warning, palette::amber()),
            (Severity::Information, palette::accent()),
            (Severity::Hint, palette::muted()),
        ] {
            let s = diagnostic_style(sev);
            assert!(s.add_modifier.contains(Modifier::UNDERLINED));
            assert_eq!(s.underline_color, Some(color));
        }
    }
}
