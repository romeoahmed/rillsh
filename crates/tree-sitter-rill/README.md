# Tree-sitter Rill

This package supplies incremental syntax trees, highlighting and lexical-scope
queries for editors. Rill itself uses `rill-syntax` to parse programs and decide
whether a REPL entry needs another line.

The Rust binding exports `LANGUAGE`, `NODE_TYPES`, `HIGHLIGHTS_QUERY` and
`LOCALS_QUERY`. A normal Cargo build compiles the checked-in C parser and scanner
using `cc`. Regenerating the parser requires the Tree-sitter CLI.

## Source and generated files

Edit `grammar.js`, `src/scanner.c`, `queries/`, the corpus and the bindings by hand.
The external scanner recognizes command words and distinguishes horizontal application
gaps from newlines that continue an expression or pipeline. Newlines inside a block
can still separate statements when that block is nested in a list or parentheses.
The scanner retains no state between calls.

`tree-sitter generate` writes `src/parser.c`, `src/grammar.json`, `src/node-types.json`
and headers in `src/tree_sitter/`. Regenerate after a grammar change and review the
diff before committing.

## Regenerate and verify

From this package directory, install the CLI matching the locked parser library.

```sh
parser=$(cargo pkgid --locked -p tree-sitter)
cargo install --locked "tree-sitter-cli@${parser##*@}"
tree-sitter generate --js-runtime native
tree-sitter test
cargo test -p tree-sitter-rill --locked
```

The CLI bundles its JavaScript runtime. Corpus cases in `test/corpus/` pair Rill source
with its expected syntax tree. The Rust tests also check query captures, parse the
bundled standard library and compare incrementally edited trees with fresh parses,
including node ranges. See the [Tree-sitter corpus guide](https://tree-sitter.github.io/tree-sitter/creating-parsers/5-writing-tests.html)
for the test format.
