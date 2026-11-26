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

fn graph(source: &mut String, prefix: char, input: &[u8], side: usize) -> Vec<Tree> {
    let mut trees = vec![Tree::Leaf(0)];
    writeln!(source, "let {prefix}0 = 0").unwrap();
    for (index, record) in input.as_chunks::<6>().0.iter().enumerate() {
        let [kind, left, right] = record[side..side + 3] else {
            unreachable!()
        };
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
    afl::fuzz!(|input: &[u8]| {
        // At most twelve binary nodes per side; the expanded oracle stays bounded.
        if input.len() < 2 || input.len() > 74 {
            return;
        }
        let mut source = String::new();
        let a = graph(&mut source, 'a', &input[2..], 0);
        let b = graph(&mut source, 'b', &input[2..], 3);
        let left = usize::from(input[0]) % a.len();
        let right = usize::from(input[1]) % b.len();
        let comparable = a[left].comparable() && b[right].comparable();
        let expected = comparable.then(|| a[left] == b[right]);
        let module = rill_syntax::parse("graphs", &source).unwrap();
        let mut engine = Engine::default();
        engine.begin(&module).unwrap();
        rill_fuzz::pure(&mut engine, 8).unwrap();

        for (expression, expected) in [
            (format!("a{left} == b{right}"), expected),
            (format!("b{right} == a{left}"), expected),
            (format!("a{left} != b{right}"), expected.map(|equal| !equal)),
            (
                format!("a{left} == a{left}"),
                a[left].comparable().then_some(true),
            ),
        ] {
            engine
                .begin(&rill_syntax::parse("comparison", &expression).unwrap())
                .unwrap();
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
