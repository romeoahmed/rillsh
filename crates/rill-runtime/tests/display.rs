//! Interactive stream display participates in evaluation, cleanup and publication.
mod support;

use rill_runtime::{Engine, Error, Progress, host, value::Value};

fn display(engine: &mut Engine, source: &str, fail: bool) -> Result<Vec<String>, Error> {
    let module = rill_syntax::parse("display-test", source).unwrap();
    engine.begin_interactive_at(
        &module,
        rill_system::source::Directory::open(std::path::Path::new(".")).unwrap(),
    )?;
    let mut output = Vec::new();
    loop {
        if engine.step(8)? == Progress::Complete {
            return Ok(output);
        }
        engine.collect();
        if let Some(request) = engine.take_request() {
            let host::Request::Display(text) = request else {
                panic!("unexpected host effect: {request:?}");
            };
            output.push(text);
            engine.resume(if fail {
                Err(Error::new("IOError", "display destination closed"))
            } else {
                Ok(host::Response::Unit)
            })?;
        }
    }
}

#[test]
fn stream_items_display_under_gc_before_bindings_publish() {
    let mut engine = Engine::standard().unwrap();
    assert_eq!(
        display(
            &mut engine,
            "let saved = 42; range 0 3 |> map (add 1)",
            false
        )
        .unwrap(),
        ["1", "2", "3"]
    );
    assert!(engine.inspect(|value| matches!(value, Value::Unit)));
    display(&mut engine, "saved", false).unwrap();
    assert!(engine.inspect(|value| matches!(value, Value::Int(42))));
    assert_eq!(
        display(
            &mut engine,
            "items [(), \"a\\u{1b}[2J\", bytes [255]]",
            false
        )
        .unwrap(),
        ["\"a\\u{1b}[2J\"", "bytes [255]"]
    );
    let rows = display(
        &mut engine,
        r#"items [{name: "first", payload: some [40, 2]}]"#,
        false,
    )
    .unwrap();
    assert_eq!(
        rows,
        [r#"{name: "first", payload: Option.Some {value: [40, 2]}}"#]
    );
}

#[test]
fn failed_display_discards_publication_and_preserves_script_boundaries() {
    let mut engine = Engine::standard().unwrap();
    assert_eq!(
        display(&mut engine, "let pending = 1; range 0 2", true)
            .unwrap_err()
            .kind,
        "IOError"
    );
    assert_eq!(
        display(&mut engine, "pending", false).unwrap_err().kind,
        "NameError"
    );
    assert_eq!(
        display(&mut engine, "range 0 2; 42", false)
            .unwrap_err()
            .kind,
        "UnconsumedStream"
    );
    assert_eq!(
        support::run(&mut engine, "range 0 2").unwrap_err().kind,
        "UnconsumedStream"
    );
}

fn render_table(source: &str) -> String {
    let mut engine = Engine::default();
    support::run(&mut engine, source).unwrap();
    engine.inspect(|value| rill_runtime::presentation::render(value, 120).unwrap())
}

#[test]
fn record_rows_follow_the_first_rows_column_order() {
    let table = render_table(r#"[{name: "first", size: 1234}, {size: 5678, name: "other"}]"#);
    insta::assert_snapshot!(table, @"
    name  │ size
    ──────┼─────
    first │ 1234
    other │ 5678
    ");
}

#[test]
fn heterogeneous_rows_show_each_records_own_fields() {
    insta::assert_snapshot!(render_table(
        r#"[{name: "first"}, {name: "second", size: 42}]"#
    ));
}
