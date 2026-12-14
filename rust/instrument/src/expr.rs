//! The definition expression language: pure, bounded numeric formulas.
//!
//! Source text is parsed once, at compile time, into a short postfix program.
//! Evaluation runs on a fixed stack with no allocation, loops or state, so it
//! is safe at note start. Any non-finite intermediate value is a fault.
//!
//! Grammar (usual precedence, left associative):
//!
//! ```text
//! expr    := term (('+' | '-') term)*
//! term    := unary (('*' | '/') unary)*
//! unary   := '-' unary | primary
//! primary := number | name | name '(' expr (',' expr)* ')' | '(' expr ')'
//! ```
//!
//! `×`, `÷` and `−` are accepted as `*`, `/` and `-`.

/// Longest accepted expression source, in bytes.
pub const MAX_SOURCE_LEN: usize = 512;
/// Most postfix operations in one expression.
pub const MAX_OPS: usize = 128;
/// Deepest parenthesis/call/unary nesting.
pub const MAX_NESTING: usize = 24;
/// Evaluation stack size; programs needing more are rejected.
pub const MAX_STACK: usize = 32;

/// Most macros a definition may expose (owner decision, 2026-11-05: up to
/// eight, so the stock suite's pad and three knobs (`pad_x`, `pad_y`, `k1`,
/// `k2`, `k3`, [`CONTROL_NAMES`]) leave room for three more).
pub const MAX_MACROS: usize = 8;
/// The player-facing controls every stock instrument declares as macros:
/// the pad's two axes and the three knobs (each 0..1). A definition that
/// declares one of these names must keep it 0..1; its label, pole words
/// and readout are what the Sound panel shows.
pub const CONTROL_NAMES: [&str; 5] = ["pad_x", "pad_y", "k1", "k2", "k3"];
/// Most hidden named values (set by variations) a definition may declare.
pub const MAX_VALUES: usize = 16;

/// Environment slots. Built-in inputs first, then macros, then values.
pub mod slot {
    pub const V: usize = 0;
    pub const KEY: usize = 1;
    pub const HZ: usize = 2;
    pub const PITCH_T: usize = 3;
    pub const B: usize = 4;
    pub const SR: usize = 5;
    pub const ATTACK: usize = 6;
    pub const RELEASE: usize = 7;
    pub const KEY_HASH: usize = 8;
    /// Only inside `controls.release.inverse`: the heard release seconds.
    pub const HEARD: usize = 9;
    /// Only inside a lowpass `sweep`: the block's evaluated `cutoff`.
    pub const CUTOFF: usize = 10;
    /// Three per-note uniforms in [0, 1) (`rand`, `rand2`, `rand3`):
    /// deterministic from the note's onset frame and key, so a render
    /// repeats bit for bit while repeated strikes differ.
    pub const RAND: usize = 11;
    pub const RAND2: usize = 12;
    pub const RAND3: usize = 13;
    pub const MACROS: usize = 14;
    pub const VALUES: usize = MACROS + super::MAX_MACROS;
    /// Only in a character chain: the field's two axes (`x`, `y`, 0..1).
    pub const AXIS_X: usize = VALUES + super::MAX_VALUES;
    pub const AXIS_Y: usize = AXIS_X + 1;
    pub const COUNT: usize = AXIS_Y + 1;
}

/// The evaluation environment: one value per slot.
pub type Env = [f64; slot::COUNT];

/// Built-in input names and their slots.
pub const INPUTS: [(&str, usize); 14] = [
    ("v", slot::V),
    ("key", slot::KEY),
    ("hz", slot::HZ),
    ("pitch_t", slot::PITCH_T),
    ("b", slot::B),
    ("sr", slot::SR),
    ("attack", slot::ATTACK),
    ("release", slot::RELEASE),
    ("key_hash", slot::KEY_HASH),
    ("heard", slot::HEARD),
    ("cutoff", slot::CUTOFF),
    ("rand", slot::RAND),
    ("rand2", slot::RAND2),
    ("rand3", slot::RAND3),
];

/// Function names with their arity.
pub const FUNCTIONS: [(&str, usize); 8] = [
    ("min", 2),
    ("max", 2),
    ("clamp", 3),
    ("lerp", 3),
    ("pow", 2),
    ("exp", 1),
    ("log", 1),
    ("f32", 1),
];

/// Names that macros and values may not take.
pub fn reserved(name: &str) -> bool {
    INPUTS.iter().any(|(n, _)| *n == name)
        || FUNCTIONS.iter().any(|(n, _)| *n == name)
        || AXES.iter().any(|(n, _)| *n == name)
}

/// The axis names a character chain's expressions read (its field's 2D
/// control).
pub const AXES: [(&str, usize); 2] = [("x", slot::AXIS_X), ("y", slot::AXIS_Y)];

/// Which names an expression may use, by slot.
#[derive(Clone, Debug)]
pub struct Scope<'a> {
    /// Bit i allows built-in slot i.
    pub inputs: u32,
    /// Declared macro/value names and their slots.
    pub named: &'a [(String, usize)],
}
impl Scope<'_> {
    pub const NOTE: u32 = (1 << slot::V)
        | (1 << slot::KEY)
        | (1 << slot::HZ)
        | (1 << slot::PITCH_T)
        | (1 << slot::B)
        | (1 << slot::SR)
        | (1 << slot::ATTACK)
        | (1 << slot::RELEASE)
        | (1 << slot::KEY_HASH)
        | (1 << slot::RAND)
        | (1 << slot::RAND2)
        | (1 << slot::RAND3);
    fn resolve(&self, name: &str) -> Option<usize> {
        INPUTS
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, s)| *s)
            .filter(|s| self.inputs & (1 << s) != 0)
            .or_else(|| self.named.iter().find(|(n, _)| n == name).map(|(_, s)| *s))
    }
    fn allowed_names(&self) -> String {
        let mut names: Vec<&str> = INPUTS
            .iter()
            .filter(|(_, s)| self.inputs & (1 << s) != 0)
            .map(|(n, _)| *n)
            .collect();
        names.extend(self.named.iter().map(|(n, _)| n.as_str()));
        names.join(", ")
    }
}

/// A rejected expression: message only; the caller adds the JSON path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParseError {
    TooLong,
    Syntax(String),
    UnknownIdentifier {
        name: String,
        allowed: String,
    },
    UnknownFunction(String),
    Arity {
        name: String,
        expected: usize,
        found: usize,
    },
    TooComplex,
    NonFiniteConstant,
}
impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLong => write!(f, "expression is longer than {MAX_SOURCE_LEN} bytes"),
            Self::Syntax(m) => write!(f, "expression syntax: {m}"),
            Self::UnknownIdentifier { name, allowed } => {
                write!(f, "unknown identifier '{name}' (allowed here: {allowed})")
            }
            Self::UnknownFunction(name) => write!(
                f,
                "unknown function '{name}' (functions: min, max, clamp, lerp, pow, exp, log, f32)"
            ),
            Self::Arity {
                name,
                expected,
                found,
            } => write!(
                f,
                "function '{name}' takes {expected} argument(s), found {found}"
            ),
            Self::TooComplex => write!(
                f,
                "expression is too complex (limits: {MAX_OPS} operations, nesting {MAX_NESTING})"
            ),
            Self::NonFiniteConstant => write!(f, "constant part evaluates to a non-finite number"),
        }
    }
}

/// Why an evaluation failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// An intermediate or final value was NaN or infinite.
    NonFinite,
    /// `clamp(x, lo, hi)` with lo > hi.
    ClampBounds,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Const(f64),
    Load(u8),
    Neg,
    Add,
    Sub,
    Mul,
    Div,
    Min,
    Max,
    Clamp,
    Lerp,
    Pow,
    Exp,
    Log,
    F32,
}
impl Op {
    fn arity(self) -> usize {
        match self {
            Op::Const(_) | Op::Load(_) => 0,
            Op::Neg | Op::Exp | Op::Log | Op::F32 => 1,
            Op::Clamp | Op::Lerp => 3,
            _ => 2,
        }
    }
}

/// A compiled expression.
#[derive(Clone, Debug)]
pub struct Expr {
    code: Box<[Op]>,
    /// Bit i set when slot i is read.
    uses: u64,
}

#[inline]
fn maximum(a: f64, b: f64) -> f64 {
    // Values are finite here. Equal values keep +0 over -0 (IEEE maximum).
    if a > b || (a == b && b.is_sign_negative()) {
        a
    } else {
        b
    }
}
#[inline]
fn minimum(a: f64, b: f64) -> f64 {
    if a < b || (a == b && a.is_sign_negative()) {
        a
    } else {
        b
    }
}
#[inline]
fn apply(op: Op, a: f64, b: f64, c: f64) -> Result<f64, Fault> {
    let value = match op {
        Op::Neg => -a,
        Op::Add => a + b,
        Op::Sub => a - b,
        Op::Mul => a * b,
        Op::Div => a / b,
        Op::Min => minimum(a, b),
        Op::Max => maximum(a, b),
        Op::Clamp => {
            if b > c {
                return Err(Fault::ClampBounds);
            }
            // Same comparisons as f64::clamp.
            let mut x = a;
            if x < b {
                x = b;
            }
            if x > c {
                x = c;
            }
            x
        }
        Op::Lerp => a + (b - a) * c,
        Op::Pow => a.powf(b),
        Op::Exp => a.exp(),
        Op::Log => a.ln(),
        Op::F32 => a as f32 as f64,
        Op::Const(_) | Op::Load(_) => unreachable!(),
    };
    if value.is_finite() {
        Ok(value)
    } else {
        Err(Fault::NonFinite)
    }
}

impl Expr {
    /// A constant expression (JSON numbers become these).
    pub fn constant(value: f64) -> Self {
        Self {
            code: Box::new([Op::Const(value)]),
            uses: 0,
        }
    }
    /// Parse and check `source` against `scope`.
    pub fn parse(source: &str, scope: &Scope) -> Result<Self, ParseError> {
        if source.len() > MAX_SOURCE_LEN {
            return Err(ParseError::TooLong);
        }
        let tokens = lex(source)?;
        let mut parser = Parser {
            tokens: &tokens,
            at: 0,
            scope,
            depth: 0,
        };
        let tree = parser.expr()?;
        if parser.at != tokens.len() {
            return Err(ParseError::Syntax(format!(
                "unexpected {} after the expression",
                tokens[parser.at].describe()
            )));
        }
        let mut code = Vec::new();
        emit(&tree, &mut code)?;
        if code.len() > MAX_OPS {
            return Err(ParseError::TooComplex);
        }
        let mut depth = 0usize;
        let mut uses = 0u64;
        for op in &code {
            depth = depth + 1 - op.arity();
            if depth > MAX_STACK {
                return Err(ParseError::TooComplex);
            }
            if let Op::Load(s) = op {
                uses |= 1 << s;
            }
        }
        Ok(Self {
            code: code.into_boxed_slice(),
            uses,
        })
    }
    /// The value when the expression reads no inputs.
    pub fn as_constant(&self) -> Option<f64> {
        match *self.code {
            [Op::Const(value)] => Some(value),
            _ => None,
        }
    }
    /// True when the expression reads `slot`.
    pub fn reads(&self, slot: usize) -> bool {
        self.uses & (1 << slot) != 0
    }
    /// Evaluate without allocation.
    #[inline]
    pub fn eval(&self, env: &Env) -> Result<f64, Fault> {
        let mut stack = [0.0f64; MAX_STACK];
        let mut top = 0usize;
        for op in self.code.iter() {
            match *op {
                Op::Const(value) => {
                    stack[top] = value;
                    top += 1;
                }
                Op::Load(s) => {
                    stack[top] = env[s as usize];
                    top += 1;
                }
                op => {
                    let n = op.arity();
                    let base = top - n;
                    let a = stack[base];
                    let b = if n > 1 { stack[base + 1] } else { 0.0 };
                    let c = if n > 2 { stack[base + 2] } else { 0.0 };
                    stack[base] = apply(op, a, b, c)?;
                    top = base + 1;
                }
            }
        }
        let value = stack[0];
        if value.is_finite() {
            Ok(value)
        } else {
            Err(Fault::NonFinite)
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Number(f64),
    Name(String),
    Plus,
    Minus,
    Star,
    Slash,
    Open,
    Close,
    Comma,
}
impl Token {
    fn describe(&self) -> String {
        match self {
            Token::Number(n) => format!("number {n}"),
            Token::Name(n) => format!("'{n}'"),
            Token::Plus => "'+'".into(),
            Token::Minus => "'-'".into(),
            Token::Star => "'*'".into(),
            Token::Slash => "'/'".into(),
            Token::Open => "'('".into(),
            Token::Close => "')'".into(),
            Token::Comma => "','".into(),
        }
    }
}

fn lex(source: &str) -> Result<Vec<Token>, ParseError> {
    let chars: Vec<char> = source.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            c if c.is_whitespace() => i += 1,
            '+' => {
                tokens.push(Token::Plus);
                i += 1;
            }
            '-' | '\u{2212}' => {
                tokens.push(Token::Minus);
                i += 1;
            }
            '*' | '\u{00d7}' => {
                tokens.push(Token::Star);
                i += 1;
            }
            '/' | '\u{00f7}' => {
                tokens.push(Token::Slash);
                i += 1;
            }
            '(' => {
                tokens.push(Token::Open);
                i += 1;
            }
            ')' => {
                tokens.push(Token::Close);
                i += 1;
            }
            ',' => {
                tokens.push(Token::Comma);
                i += 1;
            }
            '0'..='9' | '.' => {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                    i += 1;
                }
                if i < chars.len() && (chars[i] == 'e' || chars[i] == 'E') {
                    i += 1;
                    if i < chars.len() && (chars[i] == '+' || chars[i] == '-') {
                        i += 1;
                    }
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                let text: String = chars[start..i].iter().collect();
                // Rust's parser rounds correctly, exactly as source literals do.
                let value: f64 = text
                    .parse()
                    .map_err(|_| ParseError::Syntax(format!("invalid number '{text}'")))?;
                if !value.is_finite() {
                    return Err(ParseError::NonFiniteConstant);
                }
                tokens.push(Token::Number(value));
            }
            c if c.is_ascii_alphabetic() || c == '_' => {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                tokens.push(Token::Name(chars[start..i].iter().collect()));
            }
            c => return Err(ParseError::Syntax(format!("unexpected character '{c}'"))),
        }
    }
    if tokens.is_empty() {
        return Err(ParseError::Syntax("empty expression".into()));
    }
    Ok(tokens)
}

#[derive(Debug)]
enum Node {
    Const(f64),
    Load(usize),
    Apply(Op, Vec<Node>),
}

struct Parser<'a, 'b> {
    tokens: &'a [Token],
    at: usize,
    scope: &'a Scope<'b>,
    depth: usize,
}
impl Parser<'_, '_> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }
    fn enter(&mut self) -> Result<(), ParseError> {
        self.depth += 1;
        if self.depth > MAX_NESTING {
            Err(ParseError::TooComplex)
        } else {
            Ok(())
        }
    }
    fn expr(&mut self) -> Result<Node, ParseError> {
        let mut left = self.term()?;
        while let Some(op) = match self.peek() {
            Some(Token::Plus) => Some(Op::Add),
            Some(Token::Minus) => Some(Op::Sub),
            _ => None,
        } {
            self.at += 1;
            let right = self.term()?;
            left = fold(op, vec![left, right])?;
        }
        Ok(left)
    }
    fn term(&mut self) -> Result<Node, ParseError> {
        let mut left = self.unary()?;
        while let Some(op) = match self.peek() {
            Some(Token::Star) => Some(Op::Mul),
            Some(Token::Slash) => Some(Op::Div),
            _ => None,
        } {
            self.at += 1;
            let right = self.unary()?;
            left = fold(op, vec![left, right])?;
        }
        Ok(left)
    }
    fn unary(&mut self) -> Result<Node, ParseError> {
        if self.peek() == Some(&Token::Minus) {
            self.at += 1;
            self.enter()?;
            let inner = self.unary()?;
            self.depth -= 1;
            return fold(Op::Neg, vec![inner]);
        }
        self.primary()
    }
    fn primary(&mut self) -> Result<Node, ParseError> {
        let token = self
            .peek()
            .cloned()
            .ok_or_else(|| ParseError::Syntax("expression ends early".into()))?;
        self.at += 1;
        match token {
            Token::Number(value) => Ok(Node::Const(value)),
            Token::Open => {
                self.enter()?;
                let inner = self.expr()?;
                self.depth -= 1;
                self.expect_close()?;
                Ok(inner)
            }
            Token::Name(name) => {
                if self.peek() == Some(&Token::Open) {
                    self.at += 1;
                    self.enter()?;
                    let (op, expected) = match name.as_str() {
                        "min" => (Op::Min, 2),
                        "max" => (Op::Max, 2),
                        "clamp" => (Op::Clamp, 3),
                        "lerp" => (Op::Lerp, 3),
                        "pow" => (Op::Pow, 2),
                        "exp" => (Op::Exp, 1),
                        "log" => (Op::Log, 1),
                        "f32" => (Op::F32, 1),
                        _ => return Err(ParseError::UnknownFunction(name)),
                    };
                    let mut args = vec![self.expr()?];
                    while self.peek() == Some(&Token::Comma) {
                        self.at += 1;
                        args.push(self.expr()?);
                    }
                    self.expect_close()?;
                    self.depth -= 1;
                    if args.len() != expected {
                        return Err(ParseError::Arity {
                            name,
                            expected,
                            found: args.len(),
                        });
                    }
                    fold(op, args)
                } else if FUNCTIONS.iter().any(|(n, _)| *n == name) {
                    Err(ParseError::Syntax(format!(
                        "function '{name}' needs parenthesized arguments"
                    )))
                } else {
                    self.scope.resolve(&name).map(Node::Load).ok_or_else(|| {
                        ParseError::UnknownIdentifier {
                            allowed: self.scope.allowed_names(),
                            name,
                        }
                    })
                }
            }
            other => Err(ParseError::Syntax(format!(
                "unexpected {}",
                other.describe()
            ))),
        }
    }
    fn expect_close(&mut self) -> Result<(), ParseError> {
        match self.peek() {
            Some(Token::Close) => {
                self.at += 1;
                Ok(())
            }
            Some(other) => Err(ParseError::Syntax(format!(
                "expected ')' but found {}",
                other.describe()
            ))),
            None => Err(ParseError::Syntax("missing ')'".into())),
        }
    }
}

/// Fold an operation over constant children; IEEE results equal runtime ones.
fn fold(op: Op, args: Vec<Node>) -> Result<Node, ParseError> {
    let constants: Option<Vec<f64>> = args
        .iter()
        .map(|a| match a {
            Node::Const(v) => Some(*v),
            _ => None,
        })
        .collect();
    if let Some(c) = constants {
        let get = |i: usize| c.get(i).copied().unwrap_or(0.0);
        return match apply(op, get(0), get(1), get(2)) {
            Ok(value) => Ok(Node::Const(value)),
            Err(Fault::NonFinite) => Err(ParseError::NonFiniteConstant),
            Err(Fault::ClampBounds) => Err(ParseError::Syntax(
                "clamp lower bound is above its upper bound".into(),
            )),
        };
    }
    Ok(Node::Apply(op, args))
}

fn emit(node: &Node, code: &mut Vec<Op>) -> Result<(), ParseError> {
    if code.len() > MAX_OPS {
        return Err(ParseError::TooComplex);
    }
    match node {
        Node::Const(value) => code.push(Op::Const(*value)),
        Node::Load(s) => code.push(Op::Load(*s as u8)),
        Node::Apply(op, args) => {
            for arg in args {
                emit(arg, code)?;
            }
            code.push(*op);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn note() -> Scope<'static> {
        Scope {
            inputs: Scope::NOTE,
            named: &[],
        }
    }
    fn env() -> Env {
        let mut env = [0.0; slot::COUNT];
        env[slot::V] = 0.5;
        env[slot::KEY] = 60.0;
        env[slot::HZ] = 261.0;
        env[slot::B] = 1.0;
        env[slot::SR] = 48000.0;
        env
    }
    #[test]
    fn precedence_associativity_and_unary_minus() {
        let e = Expr::parse("1 - 2 - 3 * -v / 2", &note()).unwrap();
        assert_eq!(e.eval(&env()).unwrap(), 1.0 - 2.0 - 3.0 * -0.5 / 2.0);
        let e = Expr::parse("-(key - 60) × 2 ÷ 4 − 1", &note()).unwrap();
        assert_eq!(e.eval(&env()).unwrap(), -1.0);
    }
    #[test]
    fn functions_match_rust_semantics_bit_for_bit() {
        let e = Expr::parse("clamp(hz * (12 + 18 * v) * b, 500, 16000)", &note()).unwrap();
        let hz = 261.0_f64;
        let v = 0.5_f64;
        assert_eq!(
            e.eval(&env()).unwrap().to_bits(),
            (hz * (12.0 + v * 18.0) * 1.0)
                .clamp(500.0, 16000.0)
                .to_bits()
        );
        let e = Expr::parse(
            "lerp(2, 4, v) + pow(2, 3) + exp(0) + log(1) + f32(0.1)",
            &note(),
        )
        .unwrap();
        assert_eq!(
            e.eval(&env()).unwrap(),
            3.0 + 8.0 + 1.0 + 0.0 + (0.1f32 as f64)
        );
        assert_eq!(
            Expr::parse("max(0.2, 0.65 * 2)", &note())
                .unwrap()
                .as_constant(),
            Some(1.3)
        );
    }
    #[test]
    fn rejects_unknown_names_arity_and_syntax() {
        assert!(matches!(
            Expr::parse("v * tone", &note()),
            Err(ParseError::UnknownIdentifier { name, .. }) if name == "tone"
        ));
        assert!(matches!(
            Expr::parse("heard", &note()),
            Err(ParseError::UnknownIdentifier { .. })
        ));
        assert!(matches!(
            Expr::parse("clamp(v, 1)", &note()),
            Err(ParseError::Arity {
                expected: 3,
                found: 2,
                ..
            })
        ));
        assert!(matches!(
            Expr::parse("sin(v)", &note()),
            Err(ParseError::UnknownFunction(_))
        ));
        assert!(matches!(
            Expr::parse("v +", &note()),
            Err(ParseError::Syntax(_))
        ));
        assert!(matches!(
            Expr::parse("(v", &note()),
            Err(ParseError::Syntax(_))
        ));
        assert!(matches!(
            Expr::parse("", &note()),
            Err(ParseError::Syntax(_))
        ));
        assert!(matches!(
            Expr::parse("1 / 0", &note()),
            Err(ParseError::NonFiniteConstant)
        ));
        assert!(matches!(
            Expr::parse("log(-1)", &note()),
            Err(ParseError::NonFiniteConstant)
        ));
        let deep = format!("{}v{}", "(".repeat(40), ")".repeat(40));
        assert_eq!(
            Expr::parse(&deep, &note()).unwrap_err(),
            ParseError::TooComplex
        );
        let long = vec!["v"; 100].join("+");
        assert_eq!(
            Expr::parse(&long, &note()).unwrap_err(),
            ParseError::TooComplex
        );
    }
    #[test]
    fn runtime_faults_are_reported() {
        let e = Expr::parse("log(v - 0.6)", &note()).unwrap();
        assert_eq!(e.eval(&env()), Err(Fault::NonFinite));
        let e = Expr::parse("clamp(1, v, 0)", &note()).unwrap();
        assert_eq!(e.eval(&env()), Err(Fault::ClampBounds));
        let e = Expr::parse("1 / (key - 60)", &note()).unwrap();
        assert_eq!(e.eval(&env()), Err(Fault::NonFinite));
    }
}
