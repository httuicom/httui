use super::*;

const A: &str = "```http alias=a\nGET https://a.com\n```";
const B: &str = "```http alias=b\nGET https://b.com\nAccept: application/json\n```";
const SMOKE: &str = "# API\n\nPlain prose with **bold** and a [link](https://example.com).\n\n```http alias=get1\nGET {{BASE}}/get?page=1&q=hello\nAccept: application/json\nX-Name: {{NAME}}\n```\n\n```http alias=post1\nPOST {{BASE}}/post\nContent-Type: application/json\n\n{\"name\": \"{{NAME}}\", \"page\": \"{{get1.response.body.args.page}}\"}\n```\n";

fn shapes() -> Vec<(&'static str, String)> {
    vec![
        ("empty", String::new()),
        ("single newline", "\n".into()),
        ("only blank lines", "\n\n\n".into()),
        ("prose only", "# Title\n\nA paragraph.\n\n- item\n".into()),
        (
            "prose only, no final newline",
            "# Title\n\nA paragraph.".into(),
        ),
        ("prose with trailing blank lines", "Text.\n\n\n".into()),
        ("block only", format!("{A}\n")),
        ("block only, no final newline", A.into()),
        ("prose + blank + block", format!("Intro.\n\n{A}\n")),
        ("prose glued to block", format!("Intro.\n{A}\n")),
        ("block + blank + block", format!("{A}\n\n{B}\n")),
        ("blocks back to back", format!("{A}\n{B}\n")),
        ("blocks back to back, no final newline", format!("{A}\n{B}")),
        (
            "multiple blank lines between blocks",
            format!("{A}\n\n\n\n{B}\n"),
        ),
        (
            "multiple blank lines before block",
            format!("Intro.\n\n\n{A}\n"),
        ),
        ("one leading blank line", format!("\n{A}\n")),
        ("leading blank lines", format!("\n\n{A}\n\nText\n")),
        ("leading blank lines before prose", "\n\nText\n".into()),
        (
            "trailing prose after last block",
            format!("{A}\n\nOutro.\n"),
        ),
        ("trailing prose glued, no newline", format!("{A}\nOutro.")),
        ("one blank line after last block", format!("{A}\n\n")),
        ("blank lines after last block", format!("{A}\n\n\n")),
        ("prose between blocks", format!("{A}\n\nMiddle.\n\n{B}\n")),
        (
            "non-executable fence",
            "Code:\n\n```js\nlet x = 1;\n```\n".into(),
        ),
        (
            "unclosed fence stays prose",
            "Intro\n\n```http alias=a\nGET https://a.com\n".into(),
        ),
        ("smoke note", SMOKE.into()),
    ]
}

#[test]
fn unedited_document_round_trips_byte_identically() {
    for (name, src) in shapes() {
        let doc = Document::from_markdown(&src).unwrap();
        assert_eq!(doc.to_markdown(), src, "shape: {name}");
    }
}

#[test]
fn every_shape_keeps_a_prose_landing_zone_around_blocks() {
    for (name, src) in shapes() {
        let doc = Document::from_markdown(&src).unwrap();
        let segs = doc.segments();
        assert!(segs.first().is_some_and(Segment::is_prose), "shape: {name}");
        assert!(segs.last().is_some_and(Segment::is_prose), "shape: {name}");
        assert!(
            segs.windows(2)
                .all(|w| !(w[0].is_block() && w[1].is_block())),
            "shape: {name}"
        );
        assert_eq!(doc.pads.len(), segs.len(), "shape: {name}");
    }
}

#[test]
fn unclosed_fence_parses_as_prose() {
    let doc = Document::from_markdown("```http\nGET x\n").unwrap();
    assert_eq!(doc.segment_count(), 1);
    assert!(doc.segments()[0].is_prose());
}

#[test]
fn plain_document_serializes_verbatim() {
    assert_eq!(Document::from_plain("a\n").to_markdown(), "a\n");
    assert_eq!(Document::from_plain("").to_markdown(), "");
}

#[test]
fn prose_edit_leaves_blank_lines_elsewhere_alone() {
    let mut doc = Document::from_markdown(SMOKE).unwrap();
    doc.insert_text_in_segment(0, 0, "X");
    assert_eq!(doc.to_markdown(), format!("X{SMOKE}"));
}

#[test]
fn block_edit_leaves_blank_lines_elsewhere_alone() {
    let mut doc = Document::from_markdown(SMOKE).unwrap();
    let raw = doc.segments()[1].as_block().unwrap().raw.to_string();
    let anchor = "X-Name: {{NAME}}";
    let offset = raw.find(anchor).unwrap() + anchor.len();
    doc.set_cursor(Cursor::InBlock {
        segment_idx: 1,
        offset,
    });
    doc.insert_char_at_cursor('x');
    assert_eq!(
        doc.to_markdown(),
        SMOKE.replace(anchor, "X-Name: {{NAME}}x")
    );
}

#[test]
fn typing_into_padding_then_clearing_it_restores_the_layout() {
    let src = format!("{A}\n{B}\n");
    let mut doc = Document::from_markdown(&src).unwrap();
    doc.insert_text_in_segment(2, 0, "between");
    assert_eq!(doc.to_markdown(), format!("{A}\nbetween\n{B}\n"));
    doc.delete_range_in_segment(2, 0, 7);
    assert_eq!(doc.to_markdown(), src);
}

#[test]
fn deleting_a_block_drops_only_its_lines() {
    let src = format!("Intro\n\n{A}\n\n{B}\n\nOutro\n");
    let mut doc = Document::from_markdown(&src).unwrap();
    doc.delete_block_at(1).unwrap();
    assert_eq!(doc.to_markdown(), format!("Intro\n\n\n{B}\n\nOutro\n"));
}

#[test]
fn deleting_a_block_between_padding_keeps_neighbours_glued() {
    let src = format!("{A}\n```http alias=x\nGET https://x.com\n```\n{B}\n");
    let mut doc = Document::from_markdown(&src).unwrap();
    doc.delete_block_at(3).unwrap();
    assert_eq!(doc.to_markdown(), format!("{A}\n{B}\n"));
}

#[test]
fn undo_restores_padding_with_the_segments() {
    let src = format!("Intro\n\n{A}\n\n{B}\n");
    let mut doc = Document::from_markdown(&src).unwrap();
    doc.snapshot();
    doc.delete_block_at(1).unwrap();
    assert!(doc.undo());
    assert_eq!(doc.to_markdown(), src);
    assert!(doc.redo());
    assert_eq!(doc.to_markdown(), format!("Intro\n\n\n{B}\n"));
}

#[test]
fn fence_typed_above_prose_keeps_the_blank_line_before_the_next_block() {
    let new = "```http alias=n\nGET https://n.com\n```";
    let mut doc = Document::from_markdown(&format!("More\n\n{B}\n")).unwrap();
    doc.insert_text_in_segment(0, 0, &format!("{new}\n"));
    assert!(doc.reparse_prose_at(0));
    assert_eq!(doc.to_markdown(), format!("{new}\nMore\n\n{B}\n"));
}

#[test]
fn newline_after_a_reparsed_closer_only_terminates_the_fence() {
    let new = "```http alias=n\nGET https://n.com\n```";
    let mut doc = Document::from_markdown(&format!("{A}\n")).unwrap();
    doc.insert_text_in_segment(2, 0, &format!("{new}\n"));
    assert!(doc.reparse_prose_at(2));
    assert_eq!(doc.to_markdown(), format!("{A}\n{new}\n"));
}

#[test]
fn reparse_ignores_an_unclosed_fence() {
    let mut doc = Document::from_plain("text\n```http\nGET x");
    assert!(!doc.reparse_prose_at(0));
    assert_eq!(doc.to_markdown(), "text\n```http\nGET x");
}

#[test]
fn replace_with_text_takes_layout_from_the_new_text() {
    let mut doc = Document::from_markdown("old").unwrap();
    let text = format!("\nNew.\n\n{A}\n\n");
    doc.replace_with_text(
        &text,
        Cursor::InProse {
            segment_idx: 0,
            offset: 0,
        },
    )
    .unwrap();
    assert_eq!(doc.to_markdown(), text);
}

#[test]
fn global_offsets_point_at_each_segment_in_the_serialized_text() {
    let doc = Document::from_markdown(SMOKE).unwrap();
    let text: Vec<char> = doc.to_markdown().chars().collect();
    for (i, seg) in doc.segments().iter().enumerate() {
        let seg_text = match seg {
            Segment::Prose(r) => r.to_string(),
            Segment::Block(b) => b.to_fence_markdown(),
        };
        let start = doc.global_offset_for(i, 0);
        let found: String = text[start..start + seg_text.chars().count()]
            .iter()
            .collect();
        assert_eq!(found, seg_text, "segment {i}");
    }
}

#[test]
fn padding_maps_to_the_next_segment_or_the_end() {
    let doc = Document::from_markdown(&format!("{A}\n{B}")).unwrap();
    let a_len = A.chars().count();
    assert_eq!(doc.global_offset_for(0, 5), 0);
    assert_eq!(doc.global_offset_for(2, 0), a_len + 1);
    let end = doc.to_markdown().chars().count();
    assert_eq!(doc.global_offset_for(4, 0), end);
    assert_eq!(doc.global_offset_for(99, 0), end);
}

#[test]
fn cursor_at_global_offset_inverts_global_offset_for() {
    let doc = Document::from_markdown(SMOKE).unwrap();
    for (i, seg) in doc.segments().iter().enumerate() {
        if doc.is_padding(i) {
            continue;
        }
        let expected = match seg {
            Segment::Prose(_) => Cursor::InProse {
                segment_idx: i,
                offset: 0,
            },
            Segment::Block(_) => Cursor::InBlock {
                segment_idx: i,
                offset: 0,
            },
        };
        let global = doc.global_offset_for(i, 0);
        assert_eq!(doc.cursor_at_global_offset(global), expected, "segment {i}");
    }
}

#[test]
fn cursor_at_global_offset_lands_in_prose() {
    let doc = Document::from_markdown("hello\nworld\n").unwrap();
    assert_eq!(
        doc.cursor_at_global_offset(3),
        Cursor::InProse {
            segment_idx: 0,
            offset: 3
        }
    );
}

#[test]
fn cursor_at_global_offset_past_end_parks_on_last_segment() {
    let doc = Document::from_markdown(&format!("{A}\n")).unwrap();
    assert_eq!(
        doc.cursor_at_global_offset(9999),
        Cursor::InProse {
            segment_idx: doc.segment_count() - 1,
            offset: 0
        }
    );
}

const DB_SHUFFLED: &str =
    "```db-postgres connection=prod alias=users\nSELECT 'héllo 🎉' FROM users\n```";

#[test]
fn source_text_matches_the_file_for_every_unedited_shape() {
    for (name, src) in shapes() {
        let doc = Document::from_markdown(&src).unwrap();
        assert_eq!(doc.source_text(), src, "shape: {name}");
    }
}

#[test]
fn source_text_keeps_non_canonical_fences_verbatim() {
    let src = format!("Intro\n\n{DB_SHUFFLED}\n");
    let doc = Document::from_markdown(&src).unwrap();
    assert_ne!(doc.to_markdown(), src, "canonical form reorders the fence");
    assert_eq!(doc.source_text(), src);
}

#[test]
fn source_text_follows_typing_inside_a_block() {
    let mut doc = Document::from_markdown(&format!("{A}\n")).unwrap();
    doc.set_cursor(Cursor::InBlock {
        segment_idx: 1,
        offset: A.rfind("```").unwrap(),
    });
    for ch in "X-Partial".chars() {
        doc.insert_char_at_cursor(ch);
    }
    doc.insert_newline_at_cursor();
    assert_eq!(
        doc.source_text(),
        "```http alias=a\nGET https://a.com\nX-Partial\n```\n"
    );
    let Cursor::InBlock {
        segment_idx,
        offset,
    } = doc.cursor()
    else {
        panic!("cursor left the block");
    };
    let global = doc.source_offset_for(segment_idx, offset);
    let text: Vec<char> = doc.source_text().chars().collect();
    assert_eq!(text[global..global + 3].iter().collect::<String>(), "```");
}

#[test]
fn source_offsets_point_at_each_segment_in_the_source_text() {
    let src = format!("# Héllo 🎉\n\n{DB_SHUFFLED}\n\nOutro ü\n");
    let doc = Document::from_markdown(&src).unwrap();
    let text: Vec<char> = doc.source_text().chars().collect();
    for (i, seg) in doc.segments().iter().enumerate() {
        if doc.is_padding(i) {
            continue;
        }
        let seg_text = match seg {
            Segment::Prose(r) => r.to_string(),
            Segment::Block(b) => b.raw.to_string(),
        };
        let start = doc.source_offset_for(i, 0);
        let len = seg_text.chars().count();
        let found: String = text[start..start + len].iter().collect();
        assert_eq!(found, seg_text, "segment {i}");
        assert_eq!(doc.source_offset_for(i, len + 50), start + len, "clamped");
    }
}

#[test]
fn source_padding_maps_to_the_next_segment_or_the_end() {
    let doc = Document::from_markdown(&format!("{A}\n{DB_SHUFFLED}")).unwrap();
    let a_len = A.chars().count();
    assert_eq!(doc.source_offset_for(0, 5), 0);
    assert_eq!(doc.source_offset_for(2, 0), a_len + 1);
    let end = doc.source_text().chars().count();
    assert_eq!(doc.source_offset_for(4, 0), end);
    assert_eq!(doc.source_offset_for(99, 0), end);
}

#[test]
fn cursor_at_source_offset_inverts_source_offset_for() {
    let src = format!("Intro ü\n\n{DB_SHUFFLED}\n\nOutro\n");
    let doc = Document::from_markdown(&src).unwrap();
    for (i, seg) in doc.segments().iter().enumerate() {
        if doc.is_padding(i) {
            continue;
        }
        let len = match seg {
            Segment::Prose(r) => r.len_chars(),
            Segment::Block(b) => b.raw.len_chars(),
        };
        for offset in [0, len / 2, len] {
            let expected = match seg {
                Segment::Prose(_) => Cursor::InProse {
                    segment_idx: i,
                    offset,
                },
                Segment::Block(_) => Cursor::InBlock {
                    segment_idx: i,
                    offset,
                },
            };
            let global = doc.source_offset_for(i, offset);
            assert_eq!(
                doc.cursor_at_source_offset(global),
                expected,
                "{i}:{offset}"
            );
        }
    }
}

#[test]
fn cursor_at_source_offset_past_end_parks_on_last_segment() {
    let doc = Document::from_markdown(&format!("{A}\n")).unwrap();
    assert_eq!(
        doc.cursor_at_source_offset(9999),
        Cursor::InProse {
            segment_idx: doc.segment_count() - 1,
            offset: 0
        }
    );
}
