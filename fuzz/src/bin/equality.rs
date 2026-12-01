//! Compare shared acyclic Rill graphs with independently expanded Rust trees.
use rill_runtime::{Engine, value::Value};
use std::fmt::Write;

#[derive(Clone, PartialEq, Eq)]
enum Tree {
    Leaf(u8),
    Function,
    List(Box<Self>, Box<Self>),
    Record(Box<Self>, Box<Self>),
}

impl Tree {
    fn comparable(&self) -> bool {
        match self {
            Self::Leaf(_) => true,
            Self::Function => false,
            Self::List(a, b) | Self::Record(a, b) => a.comparable() && b.comparable(),
        }
    }
}

fn graph(source: &mut String, prefix: char, nodes: impl Iterator<Item = [u8; 3]>) -> Vec<Tree> {
    let mut trees = vec![Tree::Leaf(0)];
    writeln!(source, "let {prefix}0 = 0").unwrap();
    for (index, [kind, left, right]) in nodes.enumerate() {
        let a = usize::from(left) % trees.len();
        let b = usize::from(right) % trees.len();
        let name = index + 1;
        let (value, tree) = match kind % 3 {
            0 if kind & 64 != 0 => (String::from("{ x => x }"), Tree::Function),
            0 => ((left % 7).to_string(), Tree::Leaf(left % 7)),
            1 => (
                format!("[{prefix}{a}, {prefix}{b}]"),
                Tree::List(Box::new(trees[a].clone()), Box::new(trees[b].clone())),
            ),
            _ => (
                if kind & 128 == 0 {
                    format!("{{x: {prefix}{a}, y: {prefix}{b}}}")
                } else {
                    format!("{{y: {prefix}{b}, x: {prefix}{a}}}")
                },
                Tree::Record(Box::new(trees[a].clone()), Box::new(trees[b].clone())),
            ),
        };
        writeln!(source, "let {prefix}{name} = {value}").unwrap();
        trees.push(tree);
    }
    trees
}

fn main() {
    let [equal, reversed, unequal, reflexive] = [
        "left == right",
        "right == left",
        "left != right",
        "left == left",
    ]
    .map(|expression| rill_syntax::parse("comparison", expression).unwrap());
    afl::fuzz!(|input: &[u8]| {
        // At most twelve binary nodes per side; the expanded oracle stays bounded.
        if input.len() < 2 || input.len() > 74 {
            return;
        }
        let mut source = String::new();
        let (nodes, _) = input[2..].as_chunks::<3>();
        let (pairs, _) = nodes.as_chunks::<2>();
        let a = graph(&mut source, 'a', pairs.iter().map(|[left, _]| *left));
        let b = graph(&mut source, 'b', pairs.iter().map(|[_, right]| *right));
        let left = usize::from(input[0]) % a.len();
        let right = usize::from(input[1]) % b.len();
        writeln!(source, "let left = a{left}\nlet right = b{right}").unwrap();
        let left_comparable = a[left].comparable();
        let expected = (left_comparable && b[right].comparable()).then(|| a[left] == b[right]);
        let module = rill_syntax::parse("graphs", &source).unwrap();
        let mut engine = Engine::default();
        engine.begin(&module).unwrap();
        rill_fuzz::pure(&mut engine, 8).unwrap();

        for (expression, expected) in [
            (&equal, expected),
            (&reversed, expected),
            (&unequal, expected.map(|value| !value)),
            (&reflexive, left_comparable.then_some(true)),
        ] {
            engine.begin(expression).unwrap();
            let result = rill_fuzz::pure(&mut engine, 8);
            if let Some(expected) = expected {
                result.unwrap();
                assert!(
                    engine
                        .inspect(|value| matches!(value, Value::Bool(equal) if equal == expected))
                );
            } else {
                assert_eq!(result.unwrap_err().kind, "TypeError");
            }
        }
    });
}
