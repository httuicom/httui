use super::*;
use crate::input::types::{Motion, TextObject};

fn parts(id: char) -> Option<(String, String)> {
    match output(id) {
        Output::Parts(l, r) => Some((l, r)),
        Output::Asks(_) => None,
    }
}

#[test]
fn builtin_outputs() {
    let p = |l: &str, r: &str| Some((l.to_string(), r.to_string()));
    assert_eq!(parts('('), p("( ", " )"));
    assert_eq!(parts('['), p("[ ", " ]"));
    assert_eq!(parts('{'), p("{ ", " }"));
    assert_eq!(parts('<'), p("< ", " >"));
    assert_eq!(parts(')'), p("(", ")"));
    assert_eq!(parts(']'), p("[", "]"));
    assert_eq!(parts('}'), p("{", "}"));
    assert_eq!(parts('>'), p("<", ">"));
    assert_eq!(parts('b'), p("(", ")"));
    assert_eq!(parts('q'), p("\"", "\""));
    assert_eq!(parts('*'), p("*", "*"));
    for (id, asks) in [
        ('t', &[Ask::Tag][..]),
        ('f', &[Ask::Function][..]),
        ('?', &[Ask::Left, Ask::Right][..]),
    ] {
        match output(id) {
            Output::Asks(a) => assert_eq!(a, asks),
            Output::Parts(..) => panic!("{id} asks"),
        }
    }
}

#[test]
fn prompt_answers_build_the_parts() {
    let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        output_from('t', &a(&["a href=\"x\""])),
        ("<a href=\"x\">".into(), "</a>".into())
    );
    assert_eq!(output_from('t', &a(&[""])), ("<>".into(), "</>".into()));
    assert_eq!(output_from('f', &a(&["go"])), ("go(".into(), ")".into()));
    assert_eq!(output_from('?', &a(&["<", ">"])), ("<".into(), ">".into()));
    let labels: Vec<_> = [Ask::Tag, Ask::Function, Ask::Left, Ask::Right]
        .iter()
        .map(|a| a.label())
        .collect();
    assert_eq!(
        labels,
        [
            "Tag",
            "Function name",
            "Left surrounding",
            "Right surrounding"
        ]
    );
    assert_eq!(Input::Id(')').spec(), InputSpec::builtin(')'));
    let custom = Input::Custom("<".into(), ">".into());
    assert_eq!(custom.spec(), InputSpec::custom("<", ">"));
}

#[test]
fn redo_counts_and_forgetting_the_parts() {
    let target = EditTarget::TextObject(TextObject::Word { around: false });
    let add = Redo::Add {
        target,
        count: 1,
        left: "(".into(),
        right: ")".into(),
    };
    match add.clone().with_count(3) {
        Redo::Add { count, .. } => assert_eq!(count, 3),
        other => panic!("{other:?}"),
    }
    let ask = add.forget_parts();
    assert_eq!(
        ask,
        Redo::AddAsk {
            target,
            count: 1,
            times: None
        }
    );
    assert_eq!(
        ask.with_count(2),
        Redo::AddAsk {
            target,
            count: 2,
            times: Some(2)
        }
    );
    let kept = Redo::AddAsk {
        target: EditTarget::Motion(Motion::WordForward),
        count: 1,
        times: Some(4),
    };
    assert!(matches!(
        kept.with_count(2),
        Redo::AddAsk { times: Some(4), .. }
    ));
    let del = Redo::Delete {
        input: Input::Id(')'),
        count: 2,
    };
    assert_eq!(del.clone().with_count(5), del);
    assert_eq!(del.forget_parts(), Redo::DeleteAsk { count: None });
    assert_eq!(
        Redo::DeleteAsk { count: None }.with_count(3),
        Redo::DeleteAsk { count: Some(3) }
    );
    let rep = Redo::Replace {
        input: Input::Id(')'),
        count: 1,
        left: "[".into(),
        right: "]".into(),
    };
    assert_eq!(rep.forget_parts(), Redo::ReplaceAskBoth { count: None });
    assert_eq!(
        Redo::ReplaceAskBoth { count: None }.with_count(2),
        Redo::ReplaceAskBoth { count: Some(2) }
    );
    let rep_ask = Redo::ReplaceAsk {
        input: Input::Id('"'),
        count: 1,
    };
    assert_eq!(rep_ask.forget_parts(), Redo::ReplaceAskBoth { count: None });
}
