//! Check raw documents and independently generated JSON through the public codecs.
use rill_runtime::{Engine, value::Value};

fn main() {
    let decode =
        rill_syntax::parse("json-fuzz", "let value = from_json (args ())[0]; value").unwrap();
    let roundtrip =
        rill_syntax::parse("json-roundtrip", "from_json (to_json value) == value").unwrap();
    afl::fuzz!(|input: &[u8]| {
        if input.len() > 8192 {
            return;
        }
        let payload = input.strip_prefix(&[0]);
        let document = payload.map_or_else(
            || input.to_vec(),
            |bytes| serde_json::to_vec(&(String::from_utf8_lossy(bytes), bytes)).unwrap(),
        );
        let mut engine = Engine::standard().unwrap();
        engine.begin(&decode).unwrap();
        if let Err(error) = rill_fuzz::with_args(&mut engine, 128, vec![document]) {
            assert!(payload.is_none(), "generated JSON rejected: {error}");
            assert!(matches!(
                error.kind.as_str(),
                "DecodeError" | "ArithmeticError" | "LimitExceeded"
            ));
            return;
        }
        if let Some(bytes) = payload {
            engine.inspect(|value| {
                let Value::List(pair) = value else {
                    panic!("expected JSON array")
                };
                let [Value::String(text), Value::List(numbers)] = pair.as_slice() else {
                    panic!("wrong decoded shape")
                };
                assert_eq!(text.as_str(), String::from_utf8_lossy(bytes));
                assert_eq!(numbers.as_slice().len(), bytes.len());
                for (value, byte) in numbers.as_slice().iter().zip(bytes) {
                    assert!(matches!(value, Value::Int(n) if *n == i64::from(*byte)));
                }
            });
        }
        engine.begin(&roundtrip).unwrap();
        rill_fuzz::pure(&mut engine, 128).unwrap();
        assert!(engine.inspect(|value| matches!(value, Value::Bool(true))));
    });
}
