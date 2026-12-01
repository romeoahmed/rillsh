//! Bounded human-readable tables. Presentation never evaluates or consumes a value.
use crate::value::{Value, summary};
use std::fmt::{self, Write};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

const MAX_ROWS: usize = 100;
const MAX_COLUMNS: usize = 8;

/// Render materialized Lists and Records as width-limited tables, other values as summaries.
/// Unit has no output. Abbreviation is for display, not serialization.
#[must_use]
pub fn render(value: Value<'_>, width: usize) -> Option<String> {
    match value {
        Value::Record(fields) => Some(table(
            vec!["field".into(), "value".into()],
            fields
                .iter()
                .take(MAX_ROWS)
                .map(|(name, value)| vec![escaped(name), cell(*value)])
                .collect(),
            width,
            fields.len().saturating_sub(MAX_ROWS),
        )),
        Value::List(values) if !values.as_slice().is_empty() => {
            let values = values.as_slice();
            let omitted_rows = values.len().saturating_sub(MAX_ROWS);
            let visible = &values[..values.len().min(MAX_ROWS)];
            Some(
                record_table(visible, width, omitted_rows).unwrap_or_else(|| {
                    table(
                        vec!["#".into(), "value".into()],
                        visible
                            .iter()
                            .enumerate()
                            .map(|(index, value)| vec![index.to_string(), cell(*value)])
                            .collect(),
                        width,
                        omitted_rows,
                    )
                }),
            )
        }
        _ => summary(value),
    }
}

fn record_table(values: &[Value<'_>], width: usize, omitted_rows: usize) -> Option<String> {
    let Value::Record(first) = values.first()? else {
        return None;
    };
    if first.is_empty() {
        return None;
    }
    let names: Vec<_> = first.keys().take(MAX_COLUMNS).collect();
    let rows = values
        .iter()
        .map(|value| {
            let Value::Record(fields) = value else {
                return None;
            };
            if fields.len() != first.len() {
                return None;
            }
            names
                .iter()
                .map(|name| fields.get(*name).map(|value| cell(*value)))
                .collect()
        })
        .collect::<Option<_>>()?;
    let mut output = table(
        names.iter().map(|name| escaped(name)).collect(),
        rows,
        width,
        omitted_rows,
    );
    if first.len() > MAX_COLUMNS {
        output.push('\n');
        output.push_str(&fit("… additional fields omitted", width));
    }
    Some(output)
}

/// A bounded structural preview for streamed rows and nested table cells.
/// It neither drains resources nor evaluates functions.
#[must_use]
pub fn compact(value: Value<'_>) -> String {
    preview(format_args!("{}", Brief(value, 0)))
}
struct Brief<'gc>(Value<'gc>, usize);
impl fmt::Display for Brief<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.1 == 4 {
            return f.write_str("…");
        }
        match self.0 {
            Value::List(list) => {
                f.write_str("[")?;
                for (index, value) in list.as_slice().iter().take(8).enumerate() {
                    if index != 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{}", Brief(*value, self.1 + 1))?;
                }
                if list.as_slice().len() > 8 {
                    f.write_str(", …")?;
                }
                f.write_str("]")
            }
            Value::Record(fields) => fields_preview(f, &fields, self.1),
            Value::Adt(value) => {
                write!(f, "{}", value.descriptor.name)?;
                if !value.fields.is_empty() {
                    f.write_str(" ")?;
                    fields_preview(f, &value.fields, self.1)?;
                }
                Ok(())
            }
            Value::Bytes(bytes) => {
                f.write_str("bytes [")?;
                for (index, byte) in bytes.0.iter().take(16).enumerate() {
                    if index != 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{byte}")?;
                }
                if bytes.0.len() > 16 {
                    write!(f, ", …; {} bytes", bytes.0.len())?;
                }
                f.write_str("]")
            }
            value => f.write_str(&summary(value).unwrap_or_else(|| "()".into())),
        }
    }
}
fn fields_preview(
    f: &mut fmt::Formatter<'_>,
    fields: &indexmap::IndexMap<String, Value<'_>>,
    depth: usize,
) -> fmt::Result {
    f.write_str("{")?;
    for (index, (name, value)) in fields.iter().take(8).enumerate() {
        if index != 0 {
            f.write_str(", ")?;
        }
        write!(f, "{}: {}", name.escape_debug(), Brief(*value, depth + 1))?;
    }
    if fields.len() > 8 {
        f.write_str(", …")?;
    }
    f.write_str("}")
}

fn cell(value: Value<'_>) -> String {
    match value {
        Value::String(text) => escaped(&text),
        _ => compact(value),
    }
}

fn escaped(text: &str) -> String {
    let mut output: String = text
        .chars()
        .take(256)
        .flat_map(char::escape_debug)
        .collect();
    if text.chars().nth(256).is_some() {
        output.push('…');
    }
    output
}

fn table(
    headers: Vec<String>,
    rows: Vec<Vec<String>>,
    width: usize,
    omitted_rows: usize,
) -> String {
    let width = width.min(240);
    let content_width = width.saturating_sub((headers.len() - 1) * 3);
    let mut widths: Vec<_> = headers
        .iter()
        .enumerate()
        .map(|(index, header)| {
            rows.iter()
                .map(|row| row[index].width())
                .fold(header.width().max(1), usize::max)
        })
        .collect();
    while widths.iter().sum::<usize>() > content_width {
        let Some((_, widest)) = widths
            .iter_mut()
            .enumerate()
            .max_by_key(|(_, width)| **width)
        else {
            break;
        };
        *widest -= 1;
    }
    let format_row = |row: Vec<String>| {
        let mut output = String::new();
        for (index, (text, &column_width)) in row.into_iter().zip(&widths).enumerate() {
            let text = fit(&text, column_width);
            output.push_str(&text);
            if index + 1 < widths.len() {
                output.extend(std::iter::repeat_n(
                    ' ',
                    column_width.saturating_sub(text.width()),
                ));
                output.push_str(" │ ");
            }
        }
        output
    };
    let mut lines = vec![
        format_row(headers),
        widths
            .iter()
            .map(|width| "─".repeat(*width))
            .collect::<Vec<_>>()
            .join("─┼─"),
    ];
    lines.extend(rows.into_iter().map(format_row));
    if omitted_rows != 0 {
        lines.push(format!("… {omitted_rows} more rows"));
    }
    lines
        .into_iter()
        .map(|line| fit(&line, width))
        .collect::<Vec<_>>()
        .join("\n")
}

fn fit(text: &str, width: usize) -> String {
    if text.width() <= width {
        return text.into();
    }
    if width == 0 {
        return String::new();
    }
    let mut used = 0;
    let mut output = String::new();
    for grapheme in text.graphemes(true) {
        let next = used + grapheme.width();
        if next >= width {
            break;
        }
        output.push_str(grapheme);
        used = next;
    }
    output.push('…');
    output
}

/// Bound formatting itself, including escaping, rather than truncating an allocated result.
pub(crate) fn preview(arguments: fmt::Arguments<'_>) -> String {
    struct Buffer(String);
    impl Write for Buffer {
        fn write_str(&mut self, text: &str) -> fmt::Result {
            let available = 1024 - self.0.len();
            if text.len() <= available {
                self.0.push_str(text);
                return Ok(());
            }
            self.0
                .push_str(&text[..text.floor_char_boundary(available)]);
            Err(fmt::Error)
        }
    }
    let mut buffer = Buffer(String::new());
    if fmt::write(&mut buffer, arguments).is_err() {
        buffer.0.push('…');
    }
    buffer.0
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn narrow_tables_and_large_escaped_values_remain_bounded() {
        for width in 0..32 {
            let output = table(
                vec!["column".into(); 8],
                vec![vec!["value".into(); 8]],
                width,
                2,
            );
            assert!(output.lines().all(|line| line.width() <= width));
        }
        let output = preview(format_args!("{:?}", "\x1b".repeat(10_000)));
        assert!(output.len() <= 1027);
        assert!(!output.contains('\x1b'));
        assert!(output.ends_with('…'));
    }

    #[test]
    fn cells_escape_controls_and_truncate_at_grapheme_boundaries() {
        assert_eq!(escaped("a\x1b[31m\nb"), "a\\u{1b}[31m\\nb");
        assert_eq!(fit("e\u{301}clair", 3), "e\u{301}c…");
        assert_eq!(fit("\u{754c}\u{754c}", 3), "\u{754c}…");
        let output = table(
            vec!["name".into(), "value".into()],
            vec![vec!["x".repeat(80), "y".repeat(80)]],
            24,
            3,
        );
        assert!(output.lines().all(|line| line.width() <= 24));
        assert!(output.ends_with("… 3 more rows"));
    }

    proptest::proptest! {
        #[test]
        fn escaped_tables_fit_the_requested_terminal_width(
            text in "(?s).{0,300}",
            width in 0_usize..241,
        ) {
            let text = escaped(&text);
            let output = table(
                vec!["field".into(), "value".into()],
                vec![vec![text.clone(), text]],
                width,
                1,
            );
            proptest::prop_assert!(output.lines().all(|line| line.width() <= width));
            proptest::prop_assert!(!output.chars().any(|c| c.is_control() && c != '\n'));
        }
    }
}
