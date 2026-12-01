//! Observe producer acquisition and release from outside the evaluated program.
use rill_runtime::{
    Engine,
    host::{Request, Response},
    value::Value,
};

fn main() {
    afl::fuzz!(|data: &[u8]| {
        let count = i64::from(data.first().copied().unwrap_or(0) % 32);
        let demand = i64::from(data.get(1).copied().unwrap_or(0) % 32);
        let fail_at = data.get(2).map_or(-1, |byte| i64::from(byte % 32));
        let fuel = data.get(3).map_or(16, |byte| usize::from(byte % 32) + 1);
        let failed = (0..=count).contains(&fail_at) && fail_at < demand;
        let consumed = if failed { fail_at } else { count.min(demand) };
        let source = format!(
            r#"seq.produce {{
  acquire: {{ () => print "acquire"; 0 }},
  step: {{ n => if n == {fail_at} then raise (error "StepFailure" "step")
                 else if n < {count} then some [n * n, n + 1] else Option.None }},
  release: {{ state reason => print (string state + " " + (match reason of {{
    seq.CloseReason.Cutoff => "cutoff", seq.CloseReason.Exhausted => "exhausted",
    seq.CloseReason.Failed {{error}} => error.kind, _ => "unexpected"
  }})) }}
}} |> take {demand} |> sum"#,
        );
        let module = rill_syntax::parse("producer-fuzz", &source).unwrap();
        let mut engine = Engine::standard().unwrap();
        engine.begin(&module).unwrap();
        let mut events = Vec::new();
        let result = rill_fuzz::drive(&mut engine, fuel, |request| {
            let Request::Write(bytes) = request else {
                panic!("unexpected effect {request:?}")
            };
            events.extend_from_slice(&bytes);
            Response::Unit
        });
        if failed {
            assert_eq!(result.unwrap_err().kind, "StepFailure");
        } else {
            result.unwrap();
            let expected: i64 = (0..consumed).map(|n| n * n).sum();
            assert!(engine.inspect(|value| matches!(value, Value::Int(n) if n == expected)));
        }
        if demand == 0 {
            assert_eq!(events, b"");
        } else {
            let reason = if failed {
                "StepFailure"
            } else if demand <= count {
                "cutoff"
            } else {
                "exhausted"
            };
            assert_eq!(events, format!("acquire\n{consumed} {reason}\n").as_bytes());
        }
    });
}
