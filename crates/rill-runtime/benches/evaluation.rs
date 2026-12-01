//! Prepared evaluation excludes parsing and engine setup; source-to-result includes both.
//! Constructor workloads isolate shape validation and ordered payload construction.
mod support;

use criterion::{BatchSize, Criterion, criterion_group, criterion_main};
use rill_runtime::{Engine, value::Value};
use rill_syntax::parse;
use support::{finish, prepared};

const SOURCE: &str = r"
let count = rec { loop n total =>
  if n == 0 then total else loop (n - 1) (total + 1)
}
count 1000 0
";

fn evaluation(c: &mut Criterion) {
    let module = parse("count", SOURCE).unwrap();
    prepared(
        c,
        "evaluate/tail-calls",
        Engine::default,
        &[],
        &module,
        |value| matches!(value, Value::Int(1000)),
    );
    c.bench_function("continuation/switch", |b| {
        b.iter_batched_ref(
            || {
                let mut engine = Engine::default();
                engine.begin(&module).unwrap();
                engine.suspend(1).unwrap();
                engine.begin(&module).unwrap();
                engine
            },
            |engine| {
                engine.suspend(2).unwrap();
                engine.activate(1).unwrap();
                engine.suspend(1).unwrap();
                engine.activate(2).unwrap();
            },
            BatchSize::LargeInput,
        );
    });
    c.bench_function("source-to-result/tail-calls", |b| {
        b.iter(|| {
            let module = parse("count", SOURCE).unwrap();
            let mut engine = Engine::default();
            engine.begin(&module).unwrap();
            finish(&mut engine);
            assert!(engine.inspect(|v| matches!(v, Value::Int(1000))));
        });
    });
}

fn completion(c: &mut Criterion) {
    let mut engine = Engine::standard().unwrap();
    let fields = (0..10_000)
        .map(|index| format!("field_{index:05}: {index}"))
        .collect::<Vec<_>>()
        .join(", ");
    engine
        .begin(&parse("metadata", &format!("let namespace = {{{fields}}}")).unwrap())
        .unwrap();
    finish(&mut engine);
    for (benchmark, input, expected) in [
        ("completion/published", "ma", "map"),
        (
            "completion/wide-record",
            "namespace.field_09",
            "field_09000",
        ),
    ] {
        let query = rill_syntax::completion::query(input, input.len()).unwrap();
        assert!(
            engine
                .complete(&query)
                .iter()
                .any(|(candidate, _)| candidate == expected)
        );
        c.bench_function(benchmark, |b| {
            b.iter(|| engine.complete(std::hint::black_box(&query)));
        });
    }
}

fn session(c: &mut Criterion) {
    let mut session = Engine::standard().unwrap();
    let publication = parse(
        "publication",
        "let saved = do { let data = [40, 2]; { a b => a + b + data[0] } 0 }; ()",
    )
    .unwrap();
    let invoke = parse("invoke", "saved 2").unwrap();
    c.bench_function("session/replace-partial", |b| {
        b.iter(|| {
            session.begin(&publication).unwrap();
            finish(&mut session);
        });
        session.begin(&invoke).unwrap();
        finish(&mut session);
        assert!(session.inspect(|v| matches!(v, Value::Int(42))));
    });
    for count in [32, 4096] {
        let declarations = (0..count)
            .map(|index| format!("let binding_{index} = {index}"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut session = Engine::default();
        session
            .begin(&parse("bindings", &declarations).unwrap())
            .unwrap();
        finish(&mut session);
        let read = parse("read", "binding_0").unwrap();
        c.bench_function(&format!("session/read-global/{count}"), |b| {
            b.iter(|| {
                session.begin(&read).unwrap();
                finish(&mut session);
            });
            assert!(session.inspect(|v| matches!(v, Value::Int(0))));
        });
    }
}

fn json(c: &mut Criterion) {
    let fixture = parse(
        "json-data",
        r#"let rows = range 0 1000 |> map { n => {name: "sample", data: [n, true, null]} } |> collect"#,
    ).unwrap();
    let encode = parse("json-encode", "to_json rows").unwrap();
    prepared(
        c,
        "json/encode-records",
        || Engine::standard().unwrap(),
        &[&fixture],
        &encode,
        |value| {
            matches!(value, Value::Bytes(bytes)
            if bytes.0.starts_with(br#"[{"name":"sample","data":[0,true,null]}"#)
                && bytes.0.ends_with(br#"{"name":"sample","data":[999,true,null]}]"#))
        },
    );
}

fn allocation(c: &mut Criterion) {
    for (name, source, expected) in [
        (
            "gc/discarded-cycles",
            r"let repeat = rec { loop n => if n == 0 then 0 else do {
  let discarded = rec { self () => self () }
  loop (n - 1)
} }
repeat 1000"
                .into(),
            0,
        ),
        (
            "gc/scalar-materialization",
            format!("text.scalars '{}' |> length", "x".repeat(10_000)),
            10_000,
        ),
    ] {
        let module = parse(name, &source).unwrap();
        prepared(
            c,
            name,
            || Engine::standard().unwrap(),
            &[],
            &module,
            |value| matches!(value, Value::Int(n) if n == expected),
        );
    }
}

fn record_patterns(c: &mut Criterion) {
    for width in [8, 1024] {
        let fields = (0..width)
            .map(|index| format!("field_{index}: {index}"))
            .collect::<Vec<_>>()
            .join(", ");
        let pattern = (0..width / 2)
            .rev()
            .map(|index| format!("field_{index}: _"))
            .chain(std::iter::once("..rest".into()))
            .collect::<Vec<_>>()
            .join(", ");
        let declaration = parse("declaration", &format!("let row = {{{fields}}}")).unwrap();
        let application = parse("matching", &format!("let {{{pattern}}} = row; rest")).unwrap();
        prepared(
            c,
            &format!("match/record-rest/{width}"),
            Engine::default,
            &[&declaration],
            &application,
            |value| matches!(value, Value::Record(fields) if fields.len() == width / 2),
        );
    }
}

fn constructors(c: &mut Criterion) {
    for width in [8, 1024] {
        let names = (0..width)
            .map(|index| format!("field_{index}"))
            .collect::<Vec<_>>();
        let fields = names
            .iter()
            .rev()
            .enumerate()
            .map(|(index, name)| format!("{name}: {index}"))
            .collect::<Vec<_>>()
            .join(", ");
        let declaration = parse(
            "declaration",
            &format!(
                "struct Row {{{}}}; let fields = {{{fields}}}",
                names.join(", ")
            ),
        )
        .unwrap();
        let application = parse("construction", "Row fields").unwrap();
        prepared(
            c,
            &format!("construct/fields/{width}"),
            Engine::default,
            &[&declaration],
            &application,
            |value| matches!(value, Value::Adt(value) if value.fields.len() == width),
        );
        let pattern = names
            .iter()
            .rev()
            .map(|name| format!("{name}: _"))
            .collect::<Vec<_>>()
            .join(", ");
        let row = parse("row", "let row = Row fields").unwrap();
        let matching = parse(
            "matching",
            &format!("match row of {{ Row {{{pattern}}} => true }}"),
        )
        .unwrap();
        prepared(
            c,
            &format!("match/nominal-fields/{width}"),
            Engine::default,
            &[&declaration, &row],
            &matching,
            |value| matches!(value, Value::Bool(true)),
        );
    }
}

fn stable_sort(c: &mut Criterion) {
    let rows = parse("rows", "let rows = range 0 1000 |> collect |> reverse").unwrap();
    let sort = parse("sort", "rows |> sort_by { n => rem n 10 }").unwrap();
    let mut expected: Vec<_> = (0_i64..1000).rev().collect();
    expected.sort_by_key(|n| n % 10);
    prepared(
        c,
        "sort/prepared-equal-keys",
        || Engine::standard().unwrap(),
        &[&rows],
        &sort,
        |value| {
            let Value::List(sorted) = value else {
                return false;
            };
            let sorted = sorted.as_slice();
            sorted.len() == expected.len()
                && sorted
                    .iter()
                    .zip(expected)
                    .all(|(value, n)| matches!(value, Value::Int(actual) if *actual == n))
        },
    );
}

fn pipelines(c: &mut Criterion) {
    for (name, source, expected) in [
        (
            "evaluate/sequential-flat-map",
            "range 0 100 |> flat_map { n => range 0 10 } |> sum",
            4_500,
        ),
        (
            "evaluate/grouping",
            "range 0 1000 |> count_by { n => string (rem n 10) } |> entries |> map { [key, count] => count } |> sum",
            1_000,
        ),
        (
            "evaluate/json-roundtrip",
            "range 0 1000 |> collect |> to_json |> from_json |> sum",
            499_500,
        ),
        (
            "evaluate/lazy-map-filter-fold",
            "range 0 1000 |> map (add 1) |> filter { n => rem n 2 == 0 } |> fold add 0",
            250_500,
        ),
        (
            "evaluate/producer-lifecycle",
            r"seq.produce {
  acquire: { () => 0 },
  step: { n => if n < 1000 then some [n, n + 1] else Option.None },
  release: { state reason => () }
} |> sum",
            499_500,
        ),
        (
            "evaluate/merge-transforms",
            "merge [range 0 1000 |> map (add 1), range 0 1000 |> filter { n => rem n 2 == 0 }] |> sum",
            750_000,
        ),
    ] {
        let module = parse(name, source).unwrap();
        prepared(
            c,
            name,
            || Engine::standard().unwrap(),
            &[],
            &module,
            |value| matches!(value, Value::Int(n) if n == expected),
        );
    }
}
criterion_group!(
    benches,
    evaluation,
    completion,
    session,
    stable_sort,
    pipelines,
    json,
    constructors,
    record_patterns,
    allocation
);
criterion_main!(benches);
