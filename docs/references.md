# References

The [language](language.md), [execution](execution.md) and [interaction](interaction.md)
references define Rill behavior. The sources below explain the standards and libraries
behind those choices. Consult the committed Cargo lockfiles for the versions in use.

## Language and runtime

| Topic                                                                    | Upstream reference                                                                                                                                                          |
| ------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Contextual tokens and parser composition                                 | [Logos handbook](https://logos.maciej.codes/) and [Chumsky](https://docs.rs/chumsky/latest/chumsky/)                                                                        |
| Arena roots, write barriers and collection debt                          | [gc-arena](https://docs.rs/gc-arena/latest/gc_arena/)                                                                                                                       |
| Shared byte slices, ordered record fields and generational resource keys | [Bytes](https://docs.rs/bytes/latest/bytes/struct.Bytes.html), [IndexMap](https://docs.rs/indexmap/latest/indexmap/) and [SlotMap](https://docs.rs/slotmap/latest/slotmap/) |
| Checked numeric conversions                                              | [ToPrimitive](https://docs.rs/num-traits/latest/num_traits/cast/trait.ToPrimitive.html)                                                                                     |
| JSON grammar, object names and number syntax                             | [RFC 8259, sections 4–6](https://www.rfc-editor.org/rfc/rfc8259#section-4)                                                                                                  |
| JSON visitors, serializers and borrowed input                            | [Serde](https://serde.rs/) and [serde_json](https://docs.rs/serde_json/latest/serde_json/)                                                                                  |

RFC 8259 recommends unique object names and allows implementations to limit numeric
range and precision. Rill rejects duplicate names and requires each number to fit
the language kind selected by its spelling. See [JSON documents](execution.md#json-documents).

## Unix and the terminal

| Topic                                                     | Upstream reference                                                                                                                                                                                                     |
| --------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Process groups, descriptors, signals and terminal control | [POSIX.1-2024](https://pubs.opengroup.org/onlinepubs/9799919799/) and [rustix](https://docs.rs/rustix/latest/rustix/)                                                                                                  |
| Asynchronous descriptor readiness and blocking workers    | [Tokio](https://docs.rs/tokio/latest/tokio/)                                                                                                                                                                           |
| User configuration and persistent state                   | [XDG Base Directory Specification](https://specifications.freedesktop.org/basedir/latest/) and [xdg](https://docs.rs/xdg/latest/xdg/)                                                                                  |
| Line editing, history and completion                      | [Reedline](https://docs.rs/reedline/latest/reedline/)                                                                                                                                                                  |
| Grapheme boundaries, terminal cells and diagnostic layout | [unicode-segmentation](https://docs.rs/unicode-segmentation/latest/unicode_segmentation/), [unicode-width](https://docs.rs/unicode-width/latest/unicode_width/) and [Ariadne](https://docs.rs/ariadne/latest/ariadne/) |
| Temporary files for external editing                      | [tempfile](https://docs.rs/tempfile/latest/tempfile/)                                                                                                                                                                  |
| Incremental parsing and editor queries                    | [Tree-sitter](https://tree-sitter.github.io/tree-sitter/)                                                                                                                                                              |

## Development and verification

- Rust language and build conventions are documented in the [Rust Reference](https://doc.rust-lang.org/stable/reference/),
  [Cargo workspace reference](https://doc.rust-lang.org/cargo/reference/workspaces.html),
  [Cargo profiles](https://doc.rust-lang.org/cargo/reference/profiles.html) and
  [Clippy lint index](https://rust-lang.github.io/rust-clippy/stable/index.html).
- For crate introductions, executable examples and documenting failures, see the
  [rustdoc book](https://doc.rust-lang.org/rustdoc/how-to-write-documentation.html)
  and [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/documentation.html).
- Rill uses [Proptest](https://proptest-rs.github.io/proptest/intro.html) for generated
  cases, [Insta](https://insta.rs/docs/quickstart/) for reviewed diagnostic snapshots,
  [Criterion](https://docs.rs/criterion/latest/criterion/) for benchmarks and
  [cargo-afl](https://github.com/rust-fuzz/afl.rs) for AFL++ instrumentation.

## Design influences

Rill draws on Scheme for lexical scope and proper tail recursion, and on Haskell for
unary application and patterns. Its data pipelines and interactive editing also draw
on Nushell and fish. See [R7RS](https://standards.scheme.org/r7rs-html5/index.html),
[Haskell expressions](https://www.haskell.org/onlinereport/haskell2010/haskellch3.html),
[Nushell](https://github.com/nushell/nushell) and [fish](https://github.com/fish-shell/fish-shell).
