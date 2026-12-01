//! Check syntax without executing input. Only numeric byte-path fixtures are evaluated.
use rill_syntax::token::{Kind, lex};
use std::os::unix::ffi::OsStrExt;

fn main() {
    afl::fuzz!(|data: &[u8]| {
        if data.len() > 8192 {
            return;
        }
        let Ok(source) = std::str::from_utf8(data) else {
            if data.len() <= 256 {
                check_native_path(data);
            }
            return;
        };
        let mut end = 0;
        let tokens = rill_syntax::token::highlight_tokens(source);
        for token in &tokens {
            assert!(end <= token.span.start && token.span.start < token.span.end);
            assert!(source.get(token.span.clone()).is_some());
            end = token.span.end;
        }
        let literal = rill_syntax::completion::path_source(data, false);
        let literal_tokens = lex(&literal).unwrap();
        assert_eq!(literal_tokens.len(), 1);
        assert!(matches!(&literal_tokens[0].kind, Kind::String(text) if text == source));
        for cursor in [0, source.len() / 2, source.len()] {
            if let Some(query) = rill_syntax::completion::query(source, cursor) {
                assert!(query.span.start <= cursor && cursor <= query.span.end);
                assert!(source.get(query.span.clone()).is_some());
                assert_eq!(
                    source.get(query.span.start..cursor),
                    Some(query.prefix.as_str())
                );
                let names = query.local_names(source);
                if let Some(root) = query.parents.first() {
                    assert!(names.is_empty() || names.as_slice() == std::slice::from_ref(root));
                } else {
                    assert!(names.iter().all(|name| name.starts_with(&query.prefix)));
                }
            }
            if let Some(query) = rill_syntax::completion::path_query(source, cursor) {
                assert!(query.span.start <= cursor && cursor <= query.span.end);
                assert!(source.get(query.span).is_some());
            }
        }
        match rill_syntax::parse("fuzz", source) {
            Ok(module) => {
                let formatted = rill_syntax::format::format(source).unwrap();
                assert_eq!(rill_syntax::format::format(&formatted).unwrap(), formatted);
                // Each source line ends with a newline in the formatted output.
                let final_newline = !source.is_empty() && !source.ends_with('\n');
                let expected = tokens
                    .into_iter()
                    .map(|token| token.kind)
                    .chain(final_newline.then_some(Kind::Newline));
                let actual = lex(&formatted).unwrap();
                assert!(
                    expected.eq(actual.into_iter().map(|token| token.kind)),
                    "{formatted:?}"
                );
                let mut engine = rill_runtime::Engine::default();
                // Beginning lowers code; imported files are opened only after stepping.
                engine.begin(&module).unwrap();
            }
            Err(errors) => {
                for error in errors {
                    assert!(source.get(error.span).is_some());
                }
            }
        }
    });
}

fn check_native_path(data: &[u8]) {
    let literal = rill_syntax::completion::path_source(data, false);
    let module = rill_syntax::parse("native-path", &literal).unwrap();
    let mut engine = rill_runtime::Engine::standard().unwrap();
    engine.begin(&module).unwrap();
    let result = rill_fuzz::pure(&mut engine, 32);
    if data.contains(&0) {
        assert_eq!(result.unwrap_err().kind, "TypeError");
    } else {
        result.unwrap();
        engine.inspect(|value| {
            let rill_runtime::value::Value::Path(path) = value else {
                panic!("expected native path")
            };
            assert_eq!(path.as_path().as_os_str().as_bytes(), data);
        });
    }
}
