# Language

Rill evaluates expressions strictly, in a defined order. Bindings are immutable and
lexically scoped. A function can return a value, perform effects, or do both.
Types are checked at runtime. Only Bool values can serve as conditions.

```rill
fn double value = value * 2
let total = [1, 2, 3] |> map double |> sum
print (string total)

let listing = plan { ^printf "%s\n" "first" "second" }
stream listing
  |> lines
  |> map { line => {name: line, selected: true} }
  |> collect
```

The value pipe `|>` passes the result on its left to the function on its right.
The first pipeline computes an Int. The second starts an external command and
collects its output as a List of Records. [Execution](execution.md) describes the
process and stream operations. [Interaction](interaction.md) covers how the shell
reads an entry and displays its result.

## Source and statements

Source is UTF-8. Identifiers use ASCII `[A-Za-z_][A-Za-z0-9_]*`; `_` alone is reserved
for patterns. Strings and paths support Unicode without automatic normalization.
`#` starts a line comment outside strings; in command words it must occur at a word
boundary. There are no block comments or history expansions.

Keywords are `let`, `fn`, `rec`, `if`, `then`, `else`, `do`, `match`, `of`, `struct`,
`enum`, `with`, `plan`, `import`, `as`, `export`, `true`, `false`, `null`, `and`, `or`
and `not`. Library names such as `map`, `run` and `string` are ordinary bindings.

A newline or semicolon separates complete statements. Indentation has no meaning.
`do { statements }` and closure bodies introduce lexical blocks: statements execute
in order and the final expression supplies the result. An empty block or one ending
in a declaration returns Unit. A trailing semicolon does not discard the result.

```rill
let result = do {
  let base = 20
  base + 22
}
```

Blocks allow expressions, command statements, `let`, `fn` and recursive function
groups. Imports, exports, `struct` and `enum` require module or REPL top level.
There are no mutable variables, assignment, `return` or `break`; use expressions,
recursion and short-circuit sequence operations.

### Newlines and completeness

- Parentheses, list elements, record values, match arms, indexes and `$(...)` allow
  multiline expressions. Nested closure bodies and `do` blocks restore statement
  separation, even inside those contexts.
- An unfinished operator continues on the next line. A following line starting with
  `|>` also continues an expression when the source is already buffered. In the REPL,
  leave `|>` at line end to request continuation before submission.
- Lists, record/type fields, enum cases and match arms require commas and allow one
  trailing comma. Newlines do not replace commas. Function parameters use whitespace.
- A function value or partial application is complete input. `f` and `x` on separate
  lines are separate statements; parenthesize a multiline application.

Before execution, the parser checks the syntax and binding structure of the entire
script, module or submitted entry, including unused functions and unselected branches.
In the editor, a diagnostic at an unfinished construct can request another line. At
EOF, the same unfinished construct is an error. Diagnostics locate the problem by
byte range in the original source. Name lookup and function application occur during
evaluation.

## Values and literals

| Value    | Meaning                                                   |
| -------- | --------------------------------------------------------- |
| Unit     | `()`; successful operation without a data result          |
| Null     | `null`; explicit absence in data, including JSON          |
| Bool     | `true` or `false`; the only conditional values            |
| Int      | Signed 64-bit integer with checked arithmetic             |
| Float    | Finite IEEE binary64 value                                |
| String   | Valid UTF-8; may contain NUL                              |
| Bytes    | Arbitrary bytes; construct with `bytes [0, 255]`          |
| Path     | POSIX path bytes without NUL; construct with `path value` |
| List     | Immutable ordered values: `[1, "two", null]`              |
| Record   | Immutable unique String keys: `{name: "file", size: 42}`  |
| ADT      | Nominal constructor identity and immutable fields         |
| Function | First-class unary callable                                |
| JobPlan  | Immutable external execution description                  |
| Job      | Session-owned job handle                                  |
| Stream   | Scoped, single-consumer stream handle                     |

Handles expose no OS descriptor or pointer identity. Job handles may persist in session
data. Streams cannot escape their execution scope, including through containers or
captured environments; see [stream ownership](execution.md#stream-ownership-and-scopes).
Null, Unit, `Option.None` and an empty stream are distinct values.

Decimal integer literals allow internal `_` separators; leading zeros remain decimal.
Float literals contain a fractional part or exponent. Double-quoted strings recognize
`\n`, `\r`, `\t`, `\\`, `\"` and `\u{hex}`; escapes must denote Unicode scalars.
Single-quoted strings are literal; use double quotes to include a single quote.
Neither form interpolates. Both may span lines, preserving contents and indentation.
Adjacent literals do not concatenate implicitly.

### Arithmetic, order and equality

Arithmetic operands must have the same numeric kind. `+`, `-` and `*` accept Ints or
Floats. `/` takes two Floats. For Ints, `div a b` truncates the quotient toward zero,
and `rem a b` gives the remainder with the dividend's sign. Overflow, division by zero
and non-finite results raise errors. Use `int` or `float` to convert between kinds.
`+` also concatenates two Strings. Use `concat` for two Lists or two Bytes values.
`sum` requires one numeric kind throughout and returns Int zero for empty input.

Ordering accepts the same numeric kind or two Strings. Strings use Unicode scalar
lexicographic order, without locale collation. Other sorting requires an appropriate
key function. Lists use zero-based Int indexing; negative or out-of-range indexes fail.
Strings have no indexing syntax: named operations distinguish bytes and scalars.
Terminal display width is a presentation concern.

Equality is structural for ordinary data: records ignore field order, ADTs require the
same type and constructor, and Int and Float remain distinct kinds. Every leaf must
support equality. If either operand contains a Function, JobPlan or resource handle,
`==` and `!=` raise TypeError even when another field already differs. Results cannot
depend on traversal order or shared storage. There is no pointer-identity operator.

## Functions and application

```rill
fn multiply factor value = factor * value
let double = multiply 2
let operations = {transform: double, accept: { x => x > 10 }}

[3, 6, 9]
  |> map operations.transform
  |> filter operations.accept
```

Application uses whitespace and associates left-to-right: `f x y` means `(f x) y`.
Parentheses group expressions; `f(x)` and comma-separated call arguments are invalid.
Functions may be passed, returned, stored in data and partially applied. Closures,
native functions and constructors with fields use the same application protocol.
Field access supplies no implicit receiver; help metadata never affects dispatch.

Anonymous functions use `{ patterns => statements }`. There must be at least one
parameter. `{}` is an empty Record; `{ => ... }` is invalid. Unit is an explicit
argument: `{ () => body }` accepts Unit, `{ _ => body }` accepts anything, and an empty
body returns Unit. Bare `f` remains a value; `f ()` calls it with Unit. Nothing becomes
a thunk or invokes a returned function implicitly.

```rill
let load = { () => read_text "settings.json" }
let summarize = { entry =>
  let name = display_path entry.name
  {name, size: entry.size}
}
```

Parameters are whitespace-separated atomic patterns: bindings, literals, `_`, Unit,
lists, records, qualified fieldless constructors or parenthesized patterns. Group a
constructor with its payload: `{ (Point {x, y}) => x + y }`. A bare name followed by a
record pattern is two parameters. Record/closure classification uses header syntax,
ignoring comments and string contents; an undecided header remains Incomplete.

Multiple parameters behave as nested unary functions. In `f (a ()) (b ())`, evaluate
`f`, evaluate `a ()`, apply the first argument, evaluate `b ()`, then apply the second.
Each parameter pattern is checked as its argument arrives; the body runs after every
header parameter has arrived. Explicitly nested closures may perform effects between
applications. A later parameter may shadow an earlier parameter; each individual pattern
must bind unique names. Applying a non-function fails at that application. There are no variadic,
default or named-call arguments.

Library functions usually take configuration before data. For example, `take 3`
returns a function you can apply to a List or Stream. Arithmetic keeps operand order.
`subtract a b` means `a - b`, so `{ x => x - 1 }` subtracts one from its input.
Partial application still evaluates the argument you supply at that point.

### Lexical scope and recursion

`let pattern = expression` evaluates once, matches atomically and installs the bindings
only on success. A failed match raises MatchError. The initializer cannot see the new
binding. Repeated names in a block/module fail; nested scopes and later REPL entries
may shadow names without changing existing closures.

`fn name patterns = expression` declares a self-recursive function. A simultaneous
`rec { fn ...; fn ... }` group contains one or more named functions. Arbitrary recursive
value initializers are not supported.

```rill
rec {
  fn even n = if n == 0 then true else odd (n - 1)
  fn odd n = if n == 0 then false else even (n - 1)
}

let count = rec { loop total n =>
  if n == 0 then total else loop (total + 1) (n - 1)
}
let from_ten = count 10
```

In a recursive function expression, the first identifier after `rec {` names the root
function; it is not a parameter. It is visible only inside that function and always
denotes the complete curried function, including from partial applications and nested
returned closures. `self` has no special meaning. A recursive expression and a group
of `fn` declarations are distinguished syntactically.

Closures retain resolved free bindings, not an entire scope or names to resolve later.
Recursive groups retain bindings needed by mutually reachable functions. An unrelated
local Stream does not prevent a closure from escaping.

Proper tail calls include direct, mutual and indirect calls and native higher-order
functions. Selected `if`/`match` branches and final block expressions inherit tail
position. Syntax-tree nesting is limited to 256 levels; live continuations to 65,536.
Exceeding a limit produces a diagnostic.

## Operators and control flow

`x |> f` evaluates `x`, then `f`, then applies `f` to the saved value. Pipes associate
left-to-right; `items |> map transform` applies the partial function `map transform`
to `items`. There are no implicit placeholders. Rewriting a pipe as `f x` would reverse
the evaluation order of its operands.

`if condition then yes else no` requires Bool and both branches, evaluating only the
selected branch. `and` and `or` short-circuit and require Bool; `not` negates Bool.
`each { item => effect item } items` sequences effects explicitly.

Precedence, tightest first:

| Level          | Forms                            |
| -------------- | -------------------------------- |
| Projection     | `value.field`, `value[index]`    |
| Application    | `f x`                            |
| Unary          | `-x`, `not x`                    |
| Multiplicative | `*`, `/`                         |
| Additive       | `+`, `-`                         |
| Comparison     | `==`, `!=`, `<`, `<=`, `>`, `>=` |
| Conjunction    | `and`                            |
| Disjunction    | `or`                             |
| Update         | `with`                           |
| Value pipe     | `\|>`                            |

Binary arithmetic and pipes associate left-to-right; comparisons do not chain.
Precedence is fixed. Parenthesize `if` and `match` as arguments; closures, records,
`do` and `plan` have explicit closing boundaries and may be passed directly.

Projection must touch its base: `items[0]` indexes, but `f [0]` passes a List.
`f items[0]` selects before calling; `(f items)[0]` indexes the result. `f -1` is
subtraction regardless of spacing; pass a negative argument as `f (-1)`.
`not p x` means `not (p x)`; `f (not x)` passes a negated Bool.

## Records and immutable updates

```rill
let entry = {name: "report.txt", size: 4096}
let larger = entry with {size: 8192}
let header = {"content-type": "application/json"}
header["content-type"]
```

Record fields evaluate in source order and must have unique keys. Identifier keys are
String literals; `{name}` abbreviates `{name: name}` with ordinary lexical lookup.
Quoted keys require a value. Computed field names use `record pairs`, whose `[key, value]`
pairs must also have unique String keys. Field order is retained for presentation.

`record.name` and `record["name"]` project data without getters, prototypes or method
binding. Missing fields raise MissingField; `lookup key record` returns Option for
expected absence. Nominal values support dot projection; String-key indexing and
`lookup` require anonymous Records. Nominal values remain distinct from
anonymous records in matching and equality.

`base with replacements` evaluates the base, then an expression producing an anonymous
Record. Every replacement key must exist. It returns a new value; shorthand fields
are allowed. `extend additions base` adds fields to an anonymous Record and rejects
collisions instead of silently replacing them.

## ADTs: products and sums

```rill
struct Point {x, y}
enum Outcome {Pending, Completed {value}, Failed {error}}

let point = Point {x: 3, y: 4}
let answer = Outcome.Completed {value: 42}
```

A `struct` declares a type with one constructor. An `enum` declares a type with a
fixed set of constructors. Together these are Rill's algebraic data types (ADTs).
Each constructor specifies its field names. The values in those fields can have any
Rill type. Matching a constructed value checks the constructor's identity as well
as its fields.

- Nonempty constructors are unary functions accepting one anonymous Record with exactly
  the declared keys, in any input order. Declarations have ordered, unique field names.
- Fieldless constructors are singleton values; calling them raises TypeError.
  `struct Empty {}` binds a singleton. An enum name binds a constructor namespace.
- An enum requires at least one case, with unique case names. Omitting a payload and
  writing an empty payload both declare a fieldless case.
- Constructor aliases retain their descriptor. Two independently declared types remain
  distinct even when their names and fields coincide. Identity never comes from JSON
  or record keys.
- Types are declared at top level, not during function evaluation. A nominal declaration
  cannot reuse its name in the same module or REPL session. Module instances are cached.
- `with` preserves the constructor and accepts only existing fields. `to_record value`
  explicitly extracts the payload. Exporting a factory without its constructor does
  not seal field access or prevent updates.

Payloads may contain other ADTs without forward field annotations. Immutable construction
cannot create user-visible cyclic data graphs.

The shared prelude types are:

```rill
enum Option {None, Some {value}}
enum Result {Ok {value}, Err {error}}
enum Control {Continue {value}, Stop {value}}
```

`some x`, `ok x` and `err e` are convenience functions. Option and Result have no
implicit unwrapping or truthiness. Control supports early termination of folds.

## Pattern matching

```rill
match answer of {
  Outcome.Completed {value} if value > 0 => value,
  Outcome.Completed {value: 0} => 0,
  Outcome.Failed {error} => raise error,
  _ => -1
}
```

`match` evaluates the subject once and tries arms in source order. When a pattern
matches, its bindings are available to that arm's guard and body. A guard must
produce Bool. A false guard advances to the next arm, an error propagates, and any
effects of the guard have already happened. Bindings stay in the arm. If no arm
matches, evaluation raises MatchError. Rill does not check exhaustiveness or
redundancy statically.

The same patterns serve `match`, `let` and function parameters:

| Pattern           | Meaning                                           |
| ----------------- | ------------------------------------------------- |
| `_`               | Ignore any value                                  |
| `name`            | Bind a new name, regardless of an outer binding   |
| Literal           | Match that literal value                          |
| `[a, b]`          | Exactly two elements                              |
| `[head, ..tail]`  | At least one element; bind the remaining List     |
| `{name, size}`    | Anonymous Record with exactly these keys          |
| `{name, ..}`      | Require `name`, ignore surplus fields             |
| `{name, ..rest}`  | Bind surplus fields as an anonymous Record        |
| `{name: n}`       | Match key `name`, bind `n`                        |
| `Point {x, ..}`   | Match this nominal constructor and declared field |
| `Outcome.Pending` | Match this fieldless singleton                    |

Patterns nest. One rest pattern is permitted, at the end. Record shorthand `name`
means `name: name`. Duplicate bindings/fields and misplaced rests fail before any
entry statement executes. `[x, x]` is invalid; use `[x, y] if x == y` in a match arm.
List rest views do not copy the full suffix on every recursive call.

Constructor paths resolve lexically to immutable descriptors; they are not arbitrary
expressions or user-defined extractors. Matching never invokes a constructor. A
non-constructor in descriptor position is an error. Match an empty nominal product as
`Empty {}`; bare `Empty` binds a name. Fieldless enum cases use qualified paths.
Nominal patterns reject undeclared keys; anonymous Record patterns do not match ADTs.
Use `to_record` for explicit structural matching.

Matching can allocate bindings but cannot consume a stream or invoke getters. There
are no pattern alternatives, implicit pinning, regex patterns or view patterns.

## Commands and plans

```rill
let message = "hello world"
^printf "%s\n" $message

let greeting = plan { ^printf "%s\n" $message | ^cat }
run greeting
```

A command statement begins with `^` and runs an external executable. Unquoted words
are literal arguments. `$message` inserts one argument even when the string contains
spaces. `|` connects processes, while `|>` applies a function to a value.

`plan { ... }` turns a pipeline into an expression. Rill evaluates argument and
redirection expressions while constructing the plan. Launching the plan starts the
processes and opens the files. A local binding named `run` affects explicit calls to
that function. Command statements always use the built-in checked runner. See
[Commands and plan construction](execution.md#commands-and-plan-construction) for
spreading, quoting and per-stage settings.

## Errors and cancellation

Language errors propagate separately from ordinary values. They unwind resource
scopes; previous external effects remain. Failed entries publish no REPL bindings,
but a successful earlier `cd`, file write or process launch is not rolled back.

```rill
match attempt { () => read_text "settings.json" } of {
  Result.Ok {value} => value,
  Result.Err {error} => "unavailable"
}
```

`attempt thunk` calls the thunk with Unit and returns Result. It establishes a cleanup
checkpoint: failure closes resources created inside; success transfers their ownership
to the caller's scope. Previously existing resources consumed by a failed operation
are closed by that operation; unrelated resources remain usable. Returning `Result.Err`
as data does not raise an error or abort a pipeline.

`attempt` catches language errors, including TypeError, MatchError, arithmetic, I/O and
checked process failures. It cannot catch host cancellation or fatal runtime failure.
Ctrl+C follows a separate unforgeable control path, performs cleanup and returns to
the interactive boundary. Scripts report unhandled errors and exit unsuccessfully.

### Error data

The prelude's nominal `Error` product has these fields:

| Field         | Contract                                                          |
| ------------- | ----------------------------------------------------------------- |
| `kind`        | String error category                                             |
| `message`     | String explanation                                                |
| `span`        | Null or Record with `source`, original `text`, `offset`, `length` |
| `notes`       | List of Strings                                                   |
| `exit_status` | Null or Int in 1–255                                              |
| `details`     | Record of String or Int facts                                     |

A span's `source` and `text` are Strings; `offset` and `length` are nonnegative byte
counts within `text` and on UTF-8 boundaries. Generated details include `io_kind`,
available `os_code` for I/O and zero-based `stage` for checked process failures.
Facts are absent when the operation supplies none.

`error kind message` supplies absent span/status and empty notes/details. `raise`
validates Error fields and propagates the error. Catching and rethrowing preserves
source and exit status. Standard-library failures point to the nearest retained user
application when available, with a note identifying the library operation. Proper
tail calls do not retain a historical stack.

## Modules and standard library

```rill
import "./geometry.rill" as geometry
fn normalize value = string value
export {normalize, convert: normalize, Point: geometry.Point}
```

Imports use literal paths at top level. Relative paths resolve against the importing
file, or the entry's working directory for a REPL source. `std:` selects only bundled
modules. File modules must be regular UTF-8 files of at most 16 MiB. Opening a
directory, FIFO or device as a module raises IOError. Imports use the literal path
or bundled name. There is no search path or hot reload.

A source has at most one top-level export table. An omitted or empty table exports
nothing. Entries select existing bindings or namespace fields; aliases choose public
names without creating local bindings. Arbitrary expressions and duplicate export
keys are invalid. The table evaluates at its position and may precede later private
declarations. The resulting immutable namespace preserves function and nominal identity.

The loader caches resolved file identities for the interpreter's lifetime, rejects
cycles and removes failed loads. Importing a module being initialized by a stopped
evaluation raises ImportBusy; resume or cancel that evaluation before retrying.
Initializers execute once in source order and may perform effects. Imports are not a
sandbox. Bundled standard-library initialization is effect-free.

### Library organization

The embedded library is versioned with the executable. Rill modules own composition,
curried interfaces and exports; runtime primitives own representation access, checked
conversions, codecs and OS effects. The private bootstrap namespace is inaccessible
to user code. There is no dynamic native-code loader or second function dispatch path.

Every standard session starts with the prelude in scope. It exports common functions
and the namespaces `core`, `seq`, `text`, `fs`, `process` and `json`. Use a namespace
for configurable operations such as `seq.collect_with` or specialized helpers such as
`text.path_bytes`. `std:core` supplies the shared Option, Result, Control and Error
types. Import `std:option`, `std:result` and `std:test` explicitly. A missing lexical
name raises an error, even when an executable of the same name is on PATH.

For sequence, file, process and JSON operations, see the
[execution reference](execution.md#core-library-contracts). The following functions
operate on individual values or materialized collections.

| Operations                                               | Contract                                                                |
| -------------------------------------------------------- | ----------------------------------------------------------------------- |
| `identity`, `compose f g value`                          | Return the input; compose `g` then `f`                                  |
| `add`, `subtract`, `multiply`, `divide`, `equal`, `less` | Curried operator equivalents                                            |
| `int`, `float`                                           | Numeric conversion; Float-to-Int truncates toward zero and checks range |
| `string`                                                 | Explicit conversion of String, Bool, Int or Float to String             |
| `length`                                                 | List elements or anonymous Record fields                                |
| `concat`, `reverse`                                      | List/Bytes concatenation; List reversal                                 |
| `entries record`, `record pairs`                         | Ordered `[key, value]` pairs and reconstruction                         |
| `text.byte_length`                                       | Byte count of String, Bytes or Path                                     |
| `text.scalars`                                           | String to List of one-scalar Strings                                    |
| `encode_utf8`, `decode_utf8`                             | String/Bytes conversion; strict decoding                                |
| `starts_with`, `ends_with`, `contains`                   | Literal predicates, pattern before String                               |
| `split delimiter string`                                 | Nonempty literal delimiter; preserve empty fields and NUL               |
| `join separator strings`                                 | Join a List of Strings without coercion                                 |
| `replace pattern replacement string`                     | Replace literal occurrences, without regex interpretation               |
| `trim string`                                            | Trim ASCII space, HT, LF, CR, FF and VT                                 |
| `text.path_bytes path`                                   | Exact native Path bytes without display escaping                        |

`replace "" replacement text` inserts `replacement` before, between and after the
Unicode scalars in `text`. For example, `replace "" "." "ab"` yields `".a.b."`.

`parse_int` and `parse_float` require the whole String to match a JSON decimal number.
Leading `+`, extra leading zeros, whitespace, trailing characters, NaN and infinity
are invalid. `parse_int` also rejects a fraction or exponent. Invalid syntax raises
DecodeError. An integer outside the Int range or a Float overflow raises ArithmeticError.
A finite Float may be rounded. Use `trim` before parsing if whitespace is expected.

Both Option and Result modules export `map`, `bind`, `unwrap_or` and `unwrap_or_else`,
with the callback/default before the container. `map` transforms Some/Ok, preserving
None/Err. `bind` requires its callback to return the same nominal Option/Result type;
other returns raise TypeError. None/Err skips the callback and passes through unchanged.
`unwrap_or` takes an eager fallback value. `unwrap_or_else` calls its fallback only on
None/Err, passing Unit for None and the error payload for Err. These are ordinary Rill
functions, with no special call or exception syntax.

`help value` describes a value without invoking it. For functions it lists the
remaining parameters and any documentation. Place consecutive `##` lines directly
above a named function to supply help text. The first line also appears in completion
suggestions. Aliases and partially applied functions retain the original documentation.

`std:test` exports `assert`, `assert_equal` and `assert_error` for ordinary Rill scripts.
Success returns Unit, failed assertions raise AssertionError and cancellation propagates.
There is no separate test syntax or implicit discovery/execution convention.
