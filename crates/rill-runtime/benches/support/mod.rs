//! Timing loop for pure evaluations with an isolated arena per iteration.
use criterion::{BatchSize, Criterion};
use rill_runtime::{Engine, Progress, value::Value};
use rill_syntax::ast::Module;

pub fn finish(engine: &mut Engine) {
    loop {
        match engine.step(1024).unwrap() {
            Progress::Complete => return,
            Progress::Yielded => {}
            Progress::Waiting => panic!("pure benchmark requested host I/O"),
        }
    }
}

pub fn prepared(
    c: &mut Criterion,
    name: &str,
    new_engine: impl Fn() -> Engine,
    fixtures: &[&Module],
    entry: &Module,
    expected: impl for<'gc> FnOnce(Value<'gc>) -> bool,
) {
    let setup = || {
        let mut engine = new_engine();
        for fixture in fixtures {
            engine.begin(fixture).unwrap();
            finish(&mut engine);
        }
        engine.begin(entry).unwrap();
        engine
    };
    let mut check = Some(expected);
    c.bench_function(name, |b| {
        if let Some(expected) = check.take() {
            let mut engine = setup();
            finish(&mut engine);
            assert!(
                engine.inspect(expected),
                "{name} returned an unexpected value"
            );
        }
        b.iter_batched_ref(setup, finish, BatchSize::LargeInput);
    });
}
