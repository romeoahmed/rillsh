//! Conservative source formatting preserves tokens, comments and literal contents.
use crate::{Diagnostic, parser::parse_with_tokens, token::Kind};

/// Normalize structural indentation and trailing horizontal whitespace.
/// Multiline strings are copied verbatim, including their leading whitespace.
///
/// # Errors
/// Returns syntax diagnostics without producing a partial formatted program.
pub fn format(source: &str) -> Result<String, Vec<Diagnostic>> {
    let (_, tokens) = parse_with_tokens("<format>", source)?;
    let mut result = String::with_capacity(source.len());
    let mut depth = 0_usize;
    let mut offset = 0;
    let mut token_index = 0;
    for line in source.split_inclusive('\n') {
        let end = offset + line.len();
        let first = token_index;
        while token_index < tokens.len() && tokens[token_index].span.start < end {
            token_index += 1;
        }
        let current = &tokens[first..token_index];
        // Only a quoted token can cross a line boundary. Its two ends may be
        // on different lines, each with exterior whitespace on the other side.
        let starts_in_string = tokens[..first].last().is_some_and(|t| t.span.end > offset);
        let ends_in_string = tokens[..token_index]
            .last()
            .is_some_and(|t| t.span.end > end);
        let text = if ends_in_string {
            line
        } else {
            line.trim_end_matches([' ', '\t', '\r', '\n'])
        };
        if starts_in_string {
            result.push_str(text);
        } else {
            let text = text.trim_start_matches([' ', '\t', '\r']);
            if !text.is_empty() {
                let closing = current
                    .iter()
                    .take_while(|token| {
                        matches!(
                            token.kind,
                            Kind::CloseBrace | Kind::CloseList | Kind::CloseParen
                        )
                    })
                    .count();
                result.extend(std::iter::repeat_n(' ', 2 * (depth - closing)));
                result.push_str(text);
            }
        }
        if !ends_in_string {
            result.push('\n');
        }
        for token in current {
            match token.kind {
                Kind::OpenBrace | Kind::OpenList | Kind::OpenParen => depth += 1,
                Kind::CloseBrace | Kind::CloseList | Kind::CloseParen => {
                    depth -= 1;
                }
                _ => {}
            }
        }
        offset = end;
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{parse, token::lex};
    #[test]
    fn formatting_keeps_comments_and_statement_boundaries() {
        let source = "do {\n\t# explain\n let x = [\n 1,\n2\n ]\nx\n}\n# final";
        assert_eq!(
            format(source).unwrap(),
            "do {\n  # explain\n  let x = [\n    1,\n    2\n  ]\n  x\n}\n# final\n"
        );
    }
    #[test]
    fn multiline_strings_preserve_only_their_interior_whitespace() {
        let source = "do {\n   let x = 'one \r\n  two' + 'three  \n  four'    \n x\n}";
        assert_eq!(
            format(source).unwrap(),
            "do {\n  let x = 'one \r\n  two' + 'three  \n  four'\n  x\n}\n"
        );
    }
    #[test]
    fn formatting_is_idempotent_and_preserves_literals_comments_and_tokens() {
        for source in [
            "do {\nlet x = [\n1,\n2\n]\nx\n}\n",
            "# explanation\n[1, 2]\n  |> map { x =>\n  x + 1\n}  \n",
            "let value = \"first\n   second  \nthird\"\nvalue",
            "^printf '%s' 'two words'\n",
        ] {
            let formatted = format(source).unwrap();
            assert_eq!(format(&formatted).unwrap(), formatted);
            let kinds = |source: &str| {
                lex(source)
                    .unwrap()
                    .into_iter()
                    .filter(|token| token.kind != Kind::Newline)
                    .map(|token| token.kind)
                    .collect::<Vec<_>>()
            };
            assert_eq!(kinds(source), kinds(&formatted));
            parse("formatted", &formatted).unwrap();
        }
    }
}
