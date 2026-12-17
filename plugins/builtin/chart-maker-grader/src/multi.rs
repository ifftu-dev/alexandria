//! Multi-variable, equation, inequality, polar, parametric, cylindrical,
//! calculus, and 3D expression parser + evaluator for the Chart Maker grader.
//!
//! Pure `no_std` + `alloc` + `libm`, fully deterministic (no RNG, no clock).
//! Mirrors the semantics of `plugins/builtin/chart-maker/ui/expr.js`.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::{E, PI};

use crate::expr::{Angle, ExprError};

const DEG: f64 = PI / 180.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CmpOp {
    Eq,
    Lt,
    Le,
    Gt,
    Ge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MultiFunc1 {
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Sinh,
    Cosh,
    Tanh,
    Ln,
    Log,
    Exp,
    Sqrt,
    Abs,
    Floor,
    Ceil,
    Round,
    Sign,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MultiFunc2 {
    Root,
    Min,
    Max,
    Mod,
    Atan2,
}

#[derive(Debug, Clone)]
pub struct Clause {
    pub op: CmpOp,
    pub left: MNode,
    pub right: MNode,
}

#[derive(Debug, Clone)]
pub struct Branch {
    pub cond: Option<Vec<Clause>>,
    pub expr: MNode,
}

#[derive(Debug, Clone)]
pub enum MNode {
    Num(f64),
    Var(String),
    Neg(Box<MNode>),
    Fact(Box<MNode>),
    Bin(char, Box<MNode>, Box<MNode>),
    Call1(MultiFunc1, Box<MNode>),
    Call2(MultiFunc2, Box<MNode>, Box<MNode>),
    Deriv(Box<MNode>),
    Integral(Box<MNode>, Box<MNode>, Box<MNode>),
    Piecewise(Vec<Branch>),
}

#[derive(Debug, Clone)]
pub struct MultiExpr {
    pub root: MNode,
    pub deg: bool,
}

#[derive(Debug, Clone)]
pub enum ParsedItem {
    Explicit2D {
        expr: MultiExpr,
        domain: Vec<Clause>,
    },
    Polar {
        expr: MultiExpr,
        domain: Vec<Clause>,
        theta_min: f64,
        theta_max: f64,
    },
    Parametric2D {
        x_expr: MultiExpr,
        y_expr: MultiExpr,
        domain: Vec<Clause>,
        t_min: f64,
        t_max: f64,
    },
    Implicit2D {
        diff: MultiExpr,
        domain: Vec<Clause>,
    },
    Inequality2D {
        diff: MultiExpr,
        op: CmpOp,
        domain: Vec<Clause>,
    },
    Explicit3D {
        expr: MultiExpr,
        domain: Vec<Clause>,
    },
    Cylindrical {
        expr: MultiExpr,
        domain: Vec<Clause>,
        theta_min: f64,
        theta_max: f64,
        z_bounds: Option<(f64, f64)>,
    },
    Parametric3D {
        x_expr: MultiExpr,
        y_expr: MultiExpr,
        z_expr: MultiExpr,
        domain: Vec<Clause>,
        u_min: f64,
        u_max: f64,
        v_min: f64,
        v_max: f64,
    },
    Implicit3D {
        diff: MultiExpr,
        domain: Vec<Clause>,
    },
}

#[derive(Debug, Clone, PartialEq)]
enum MTokKind {
    Num(f64),
    Ident(String),
    Fn(String),
    Sqrt,
    Open,
    Close,
    LBrace,
    RBrace,
    Comma,
    Colon,
    Bang,
    Op(char),
    Cmp(CmpOp),
}

#[derive(Debug, Clone)]
struct MTok {
    kind: MTokKind,
    text: String,
    at: usize,
}

fn err<T>(message: String, at: usize) -> Result<T, ExprError> {
    Err(ExprError { message, at })
}

fn parse_number(t: &str) -> f64 {
    let (int, frac) = t.split_once('.').unwrap_or((t, ""));
    let int = int.trim_start_matches('0');
    let int = if int.is_empty() { "0" } else { int };
    let json = if frac.is_empty() {
        String::from(int)
    } else {
        format!("{int}.{frac}")
    };
    serde_json::from_str(&json).unwrap_or(f64::NAN)
}

fn preprocess(source: &str) -> Vec<char> {
    let mut out = Vec::with_capacity(source.len() + 8);
    for ch in source.chars() {
        match ch {
            '²' => {
                out.push('^');
                out.push('2');
            }
            '³' => {
                out.push('^');
                out.push('3');
            }
            '⁴' => {
                out.push('^');
                out.push('4');
            }
            '−' | '–' => out.push('-'),
            '×' | '·' => out.push('*'),
            '÷' => out.push('/'),
            '≤' => {
                out.push('<');
                out.push('=');
            }
            '≥' => {
                out.push('>');
                out.push('=');
            }
            _ => out.push(ch),
        }
    }
    out
}

const KNOWN_FUNCS: [&str; 25] = [
    "atan2", "floor", "round", "deriv", "asin", "acos", "atan", "sinh", "cosh", "tanh", "sqrt",
    "root", "ceil", "sign", "sin", "cos", "tan", "log", "exp", "abs", "min", "max", "mod", "int",
    "ln",
];

fn match_word(src: &[char], i: usize, word: &str) -> bool {
    let n = word.len();
    if i + n > src.len() {
        return false;
    }
    word.chars()
        .zip(&src[i..i + n])
        .all(|(w, c)| c.to_ascii_lowercase() == w)
}

fn next_non_ws_is(src: &[char], mut i: usize, target: char) -> bool {
    while i < src.len() && src[i].is_whitespace() {
        i += 1;
    }
    i < src.len() && src[i] == target
}

fn tokenize_multi(src: &[char]) -> Result<Vec<MTok>, ExprError> {
    let mut out = Vec::new();
    let mut i = 0;
    let slice = |a: usize, b: usize| src[a..b].iter().collect::<String>();

    while i < src.len() {
        let ch = src[i];
        let at = i;
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        if ch.is_ascii_digit() || ch == '.' {
            while i < src.len() && (src[i].is_ascii_digit() || src[i] == '.') {
                i += 1;
            }
            let t = slice(at, i);
            if t.matches('.').count() > 1 {
                return err("one decimal point per number".into(), at);
            }
            if t == "." {
                return err("a digit after the decimal point".into(), at);
            }
            out.push(MTok {
                kind: MTokKind::Num(parse_number(&t)),
                text: t,
                at,
            });
            continue;
        }
        if ch == 'π' {
            i += 1;
            out.push(MTok {
                kind: MTokKind::Num(PI),
                text: "π".into(),
                at,
            });
            continue;
        }
        if ch == 'τ' {
            i += 1;
            out.push(MTok {
                kind: MTokKind::Num(2.0 * PI),
                text: "τ".into(),
                at,
            });
            continue;
        }
        if ch == 'θ' {
            i += 1;
            out.push(MTok {
                kind: MTokKind::Ident("theta".into()),
                text: "θ".into(),
                at,
            });
            continue;
        }
        if ch.is_ascii_alphabetic() {
            // Check known functions ONLY when followed by '('
            let mut matched_fn: Option<&str> = None;
            for &fname in &KNOWN_FUNCS {
                if match_word(src, i, fname) && next_non_ws_is(src, i + fname.len(), '(') {
                    matched_fn = Some(fname);
                    break;
                }
            }
            if let Some(fname) = matched_fn {
                i += fname.len();
                out.push(MTok {
                    kind: MTokKind::Fn(String::from(fname)),
                    text: slice(at, i),
                    at,
                });
                continue;
            }
            if match_word(src, i, "theta") {
                i += 5;
                out.push(MTok {
                    kind: MTokKind::Ident("theta".into()),
                    text: slice(at, i),
                    at,
                });
                continue;
            }
            if match_word(src, i, "tau") {
                i += 3;
                out.push(MTok {
                    kind: MTokKind::Num(2.0 * PI),
                    text: slice(at, i),
                    at,
                });
                continue;
            }
            if match_word(src, i, "pi") {
                i += 2;
                out.push(MTok {
                    kind: MTokKind::Num(PI),
                    text: slice(at, i),
                    at,
                });
                continue;
            }
            // Single letter constant 'e' or variable/slider parameter
            i += 1;
            let low = ch.to_ascii_lowercase();
            if low == 'e' {
                out.push(MTok {
                    kind: MTokKind::Num(E),
                    text: slice(at, i),
                    at,
                });
            } else {
                let mut name = String::new();
                name.push(ch);
                let canonical = match low {
                    'x' | 'y' | 'z' | 'r' | 't' | 'u' | 'v' => {
                        let mut s = String::new();
                        s.push(low);
                        s
                    }
                    _ => name,
                };
                out.push(MTok {
                    kind: MTokKind::Ident(canonical),
                    text: slice(at, i),
                    at,
                });
            }
            continue;
        }
        // Two-char comparison ops
        if ch == '<' && i + 1 < src.len() && src[i + 1] == '=' {
            i += 2;
            out.push(MTok {
                kind: MTokKind::Cmp(CmpOp::Le),
                text: "<=".into(),
                at,
            });
            continue;
        }
        if ch == '>' && i + 1 < src.len() && src[i + 1] == '=' {
            i += 2;
            out.push(MTok {
                kind: MTokKind::Cmp(CmpOp::Ge),
                text: ">=".into(),
                at,
            });
            continue;
        }
        i += 1;
        let kind = match ch {
            '√' => MTokKind::Sqrt,
            '(' => MTokKind::Open,
            ')' => MTokKind::Close,
            '{' => MTokKind::LBrace,
            '}' => MTokKind::RBrace,
            ',' => MTokKind::Comma,
            ':' => MTokKind::Colon,
            '!' => MTokKind::Bang,
            '=' => MTokKind::Cmp(CmpOp::Eq),
            '<' => MTokKind::Cmp(CmpOp::Lt),
            '>' => MTokKind::Cmp(CmpOp::Gt),
            '+' | '-' | '*' | '/' | '^' => MTokKind::Op(ch),
            _ => return err(format!("unexpected {ch}"), at),
        };
        out.push(MTok {
            kind,
            text: slice(at, i),
            at,
        });
    }
    Ok(out)
}

struct MParser<'a> {
    tokens: &'a [MTok],
    pos: usize,
    end: usize,
}

impl<'a> MParser<'a> {
    fn peek(&self) -> Option<&'a MTok> {
        self.tokens.get(self.pos)
    }

    fn here(&self) -> usize {
        self.peek().map_or(self.end, |t| t.at)
    }

    fn is_op(&self, ops: &[char]) -> bool {
        matches!(self.peek().map(|t| &t.kind), Some(MTokKind::Op(c)) if ops.contains(c))
    }

    fn starts_implicit(&self) -> bool {
        matches!(
            self.peek().map(|t| &t.kind),
            Some(
                MTokKind::Num(_)
                    | MTokKind::Ident(_)
                    | MTokKind::Fn(_)
                    | MTokKind::Sqrt
                    | MTokKind::Open
            )
        )
    }

    fn sum(&mut self) -> Result<MNode, ExprError> {
        let mut left = self.product()?;
        while let Some(MTokKind::Op(op @ ('+' | '-'))) = self.peek().map(|t| &t.kind) {
            let op = *op;
            self.pos += 1;
            left = MNode::Bin(op, Box::new(left), Box::new(self.product()?));
        }
        Ok(left)
    }

    fn product(&mut self) -> Result<MNode, ExprError> {
        let mut left = self.unary()?;
        loop {
            if let Some(MTokKind::Op(op @ ('*' | '/'))) = self.peek().map(|t| &t.kind) {
                let op = *op;
                self.pos += 1;
                left = MNode::Bin(op, Box::new(left), Box::new(self.unary()?));
            } else if self.starts_implicit() {
                let prev = &self.tokens[self.pos - 1];
                let next = &self.tokens[self.pos];
                let is_lit = |t: &MTok| {
                    matches!(t.kind, MTokKind::Num(_))
                        && t.text.starts_with(|c: char| c.is_ascii_digit() || c == '.')
                };
                if is_lit(prev) && is_lit(next) {
                    return err(
                        format!("an operator between {} and {}", prev.text, next.text),
                        next.at,
                    );
                }
                left = MNode::Bin('*', Box::new(left), Box::new(self.power()?));
            } else {
                return Ok(left);
            }
        }
    }

    fn unary(&mut self) -> Result<MNode, ExprError> {
        if self.is_op(&['-']) {
            self.pos += 1;
            return Ok(MNode::Neg(Box::new(self.unary()?)));
        }
        if self.is_op(&['+']) {
            self.pos += 1;
            return self.unary();
        }
        self.power()
    }

    fn power(&mut self) -> Result<MNode, ExprError> {
        let base = self.postfix()?;
        if self.is_op(&['^']) {
            self.pos += 1;
            return Ok(MNode::Bin('^', Box::new(base), Box::new(self.unary()?)));
        }
        Ok(base)
    }

    fn postfix(&mut self) -> Result<MNode, ExprError> {
        let mut arg = self.primary()?;
        while matches!(self.peek().map(|t| &t.kind), Some(MTokKind::Bang)) {
            self.pos += 1;
            arg = MNode::Fact(Box::new(arg));
        }
        Ok(arg)
    }

    fn primary(&mut self) -> Result<MNode, ExprError> {
        let Some(t) = self.peek().cloned() else {
            return err("expected an expression".into(), self.here());
        };
        match t.kind {
            MTokKind::Num(v) => {
                self.pos += 1;
                Ok(MNode::Num(v))
            }
            MTokKind::Ident(name) => {
                self.pos += 1;
                Ok(MNode::Var(name))
            }
            MTokKind::Sqrt => {
                self.pos += 1;
                Ok(MNode::Call1(MultiFunc1::Sqrt, Box::new(self.primary()?)))
            }
            MTokKind::Open => {
                self.pos += 1;
                let inner = self.sum()?;
                if !matches!(self.peek().map(|k| &k.kind), Some(MTokKind::Close)) {
                    return err("close the bracket".into(), self.here());
                }
                self.pos += 1;
                Ok(inner)
            }
            MTokKind::LBrace => {
                // Piecewise expression: { cond: expr, cond2: expr2, fallback }
                self.pos += 1;
                let start = self.pos;
                let mut depth = 1usize;
                while self.pos < self.tokens.len() && depth > 0 {
                    match self.tokens[self.pos].kind {
                        MTokKind::LBrace => depth += 1,
                        MTokKind::RBrace => depth -= 1,
                        _ => {}
                    }
                    if depth > 0 {
                        self.pos += 1;
                    }
                }
                if depth != 0 {
                    return err("close the brace }".into(), self.here());
                }
                let inner = &self.tokens[start..self.pos];
                self.pos += 1; // consume '}'
                parse_piecewise(inner, t.at)
            }
            MTokKind::Fn(fname) => {
                self.pos += 1;
                if !matches!(self.peek().map(|k| &k.kind), Some(MTokKind::Open)) {
                    return err(format!("an opening bracket after {fname}"), self.here());
                }
                self.pos += 1;
                let mut args = vec![self.sum()?];
                while matches!(self.peek().map(|k| &k.kind), Some(MTokKind::Comma)) {
                    self.pos += 1;
                    args.push(self.sum()?);
                }
                if !matches!(self.peek().map(|k| &k.kind), Some(MTokKind::Close)) {
                    return err("close the bracket".into(), self.here());
                }
                self.pos += 1;
                build_fn_call(&fname, args, t.at)
            }
            _ => err(format!("unexpected {}", t.text), t.at),
        }
    }
}

fn build_fn_call(fname: &str, mut args: Vec<MNode>, at: usize) -> Result<MNode, ExprError> {
    if fname == "deriv" {
        if args.len() != 1 {
            return err("deriv takes one expression".into(), at);
        }
        return Ok(MNode::Deriv(Box::new(args.remove(0))));
    }
    if fname == "int" {
        if args.len() != 3 {
            return err("int takes 3 arguments: int(expr, a, b)".into(), at);
        }
        let body = args.remove(0);
        let lo = args.remove(0);
        let hi = args.remove(0);
        return Ok(MNode::Integral(Box::new(body), Box::new(lo), Box::new(hi)));
    }
    let f2 = match fname {
        "root" => Some(MultiFunc2::Root),
        "min" => Some(MultiFunc2::Min),
        "max" => Some(MultiFunc2::Max),
        "mod" => Some(MultiFunc2::Mod),
        "atan2" => Some(MultiFunc2::Atan2),
        _ => None,
    };
    if let Some(f) = f2 {
        if args.len() != 2 {
            return err(format!("{fname} needs two values"), at);
        }
        let a = args.remove(0);
        let b = args.remove(0);
        return Ok(MNode::Call2(f, Box::new(a), Box::new(b)));
    }
    let f1 = match fname {
        "sin" => Some(MultiFunc1::Sin),
        "cos" => Some(MultiFunc1::Cos),
        "tan" => Some(MultiFunc1::Tan),
        "asin" => Some(MultiFunc1::Asin),
        "acos" => Some(MultiFunc1::Acos),
        "atan" => Some(MultiFunc1::Atan),
        "sinh" => Some(MultiFunc1::Sinh),
        "cosh" => Some(MultiFunc1::Cosh),
        "tanh" => Some(MultiFunc1::Tanh),
        "ln" => Some(MultiFunc1::Ln),
        "log" => Some(MultiFunc1::Log),
        "exp" => Some(MultiFunc1::Exp),
        "sqrt" => Some(MultiFunc1::Sqrt),
        "abs" => Some(MultiFunc1::Abs),
        "floor" => Some(MultiFunc1::Floor),
        "ceil" => Some(MultiFunc1::Ceil),
        "round" => Some(MultiFunc1::Round),
        "sign" => Some(MultiFunc1::Sign),
        _ => None,
    };
    if let Some(f) = f1 {
        if args.len() != 1 {
            return err(format!("{fname} takes one value"), at);
        }
        return Ok(MNode::Call1(f, Box::new(args.remove(0))));
    }
    err(format!("unknown function {fname}"), at)
}

fn parse_expr_slice(tokens: &[MTok], end: usize) -> Result<MNode, ExprError> {
    if tokens.is_empty() {
        return err("expected an expression".into(), end);
    }
    let mut p = MParser {
        tokens,
        pos: 0,
        end,
    };
    let root = p.sum()?;
    if p.pos < p.tokens.len() {
        return err(format!("unexpected {}", p.tokens[p.pos].text), p.here());
    }
    Ok(root)
}

fn split_top_level<'a>(tokens: &'a [MTok], sep: &MTokKind) -> Vec<&'a [MTok]> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (i, t) in tokens.iter().enumerate() {
        match t.kind {
            MTokKind::Open | MTokKind::LBrace => depth += 1,
            MTokKind::Close | MTokKind::RBrace => depth = depth.saturating_sub(1),
            _ if depth == 0 && &t.kind == sep => {
                parts.push(&tokens[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&tokens[start..]);
    parts
}

fn parse_clauses(tokens: &[MTok], end: usize) -> Result<Vec<Clause>, ExprError> {
    let mut parts = Vec::new();
    let mut ops = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (i, t) in tokens.iter().enumerate() {
        match t.kind {
            MTokKind::Open | MTokKind::LBrace => depth += 1,
            MTokKind::Close | MTokKind::RBrace => depth = depth.saturating_sub(1),
            MTokKind::Cmp(op) if depth == 0 => {
                parts.push(parse_expr_slice(&tokens[start..i], t.at)?);
                ops.push(op);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(parse_expr_slice(&tokens[start..], end)?);
    if ops.is_empty() {
        return err("expected a comparison like 0 <= x <= 5".into(), end);
    }
    let mut clauses = Vec::with_capacity(ops.len());
    for i in 0..ops.len() {
        clauses.push(Clause {
            op: ops[i],
            left: parts[i].clone(),
            right: parts[i + 1].clone(),
        });
    }
    Ok(clauses)
}

fn parse_piecewise(tokens: &[MTok], at: usize) -> Result<MNode, ExprError> {
    let items = split_top_level(tokens, &MTokKind::Comma);
    let mut branches = Vec::new();
    for item in items {
        let colon_pos = item.iter().position(|t| t.kind == MTokKind::Colon);
        if let Some(c) = colon_pos {
            let cond = parse_clauses(&item[..c], item[c].at)?;
            let expr = parse_expr_slice(&item[c + 1..], at)?;
            branches.push(Branch {
                cond: Some(cond),
                expr,
            });
        } else {
            let expr = parse_expr_slice(item, at)?;
            branches.push(Branch { cond: None, expr });
        }
    }
    Ok(MNode::Piecewise(branches))
}

/// Split off trailing `{ 0 <= theta <= 2*pi }` domain restriction (only when no `:` inside).
fn split_trailing_domain(tokens: &[MTok], end: usize) -> Result<(&[MTok], Vec<Clause>), ExprError> {
    if !matches!(tokens.last().map(|t| &t.kind), Some(MTokKind::RBrace)) {
        return Ok((tokens, Vec::new()));
    }
    let mut depth = 0usize;
    let mut open_idx = None;
    for i in (0..tokens.len()).rev() {
        match tokens[i].kind {
            MTokKind::RBrace => depth += 1,
            MTokKind::LBrace => {
                depth -= 1;
                if depth == 0 {
                    open_idx = Some(i);
                    break;
                }
            }
            _ => {}
        }
    }
    let Some(oi) = open_idx else {
        return Ok((tokens, Vec::new()));
    };
    if oi == 0 {
        return Ok((tokens, Vec::new()));
    }
    let inner = &tokens[oi + 1..tokens.len() - 1];
    // Piecewise has `:` inside braces; domain restrictions do not.
    if inner.iter().any(|t| t.kind == MTokKind::Colon) {
        return Ok((tokens, Vec::new()));
    }
    let clauses = parse_clauses(inner, end)?;
    Ok((&tokens[..oi], clauses))
}

fn collect_vars(node: &MNode, out: &mut Vec<String>) {
    match node {
        MNode::Num(_) => {}
        MNode::Var(v) => {
            if !out.iter().any(|x| x == v) {
                out.push(v.clone());
            }
        }
        MNode::Neg(a) | MNode::Fact(a) | MNode::Call1(_, a) | MNode::Deriv(a) => {
            collect_vars(a, out);
        }
        MNode::Bin(_, l, r) | MNode::Call2(_, l, r) => {
            collect_vars(l, out);
            collect_vars(r, out);
        }
        MNode::Integral(b, lo, hi) => {
            collect_vars(b, out);
            collect_vars(lo, out);
            collect_vars(hi, out);
        }
        MNode::Piecewise(branches) => {
            for b in branches {
                if let Some(conds) = &b.cond {
                    for c in conds {
                        collect_vars(&c.left, out);
                        collect_vars(&c.right, out);
                    }
                }
                collect_vars(&b.expr, out);
            }
        }
    }
}

fn has_var(node: &MNode, name: &str) -> bool {
    let mut v = Vec::new();
    collect_vars(node, &mut v);
    v.iter().any(|s| s == name)
}

fn extract_bounds(clauses: &[Clause], var: &str, deg: bool) -> Option<(f64, f64)> {
    let mut min_v = f64::NEG_INFINITY;
    let mut max_v = f64::INFINITY;
    let empty = BTreeMap::new();
    for c in clauses {
        if matches!(&c.left, MNode::Var(n) if n == var) && !has_var(&c.right, var) {
            let val = eval_node(&c.right, deg, &empty);
            if val.is_finite() {
                match c.op {
                    CmpOp::Le | CmpOp::Lt => max_v = libm::fmin(max_v, val),
                    CmpOp::Ge | CmpOp::Gt => min_v = libm::fmax(min_v, val),
                    CmpOp::Eq => {}
                }
            }
        } else if matches!(&c.right, MNode::Var(n) if n == var) && !has_var(&c.left, var) {
            let val = eval_node(&c.left, deg, &empty);
            if val.is_finite() {
                match c.op {
                    CmpOp::Le | CmpOp::Lt => min_v = libm::fmax(min_v, val),
                    CmpOp::Ge | CmpOp::Gt => max_v = libm::fmin(max_v, val),
                    CmpOp::Eq => {}
                }
            }
        }
    }
    if min_v.is_finite() || max_v.is_finite() {
        Some((min_v, max_v))
    } else {
        None
    }
}

/// Parse any 2D or 3D expression, equation, inequality, polar, parametric, or cylindrical form.
pub fn parse_item(source: &str, angle: Angle, is_3d: bool) -> Result<ParsedItem, ExprError> {
    let src = preprocess(source);
    let deg = angle == Angle::Deg;
    let all_tokens = tokenize_multi(&src)?;
    if all_tokens.is_empty() {
        return err("type an expression".into(), 0);
    }
    let (tokens, domain) = split_trailing_domain(&all_tokens, src.len())?;
    if tokens.is_empty() {
        return err("type an expression".into(), 0);
    }

    // Check top-level tuple `(a, b)` or `(a, b, c)` for parametric curves / surfaces
    if matches!(tokens.first().map(|t| &t.kind), Some(MTokKind::Open))
        && matches!(tokens.last().map(|t| &t.kind), Some(MTokKind::Close))
    {
        let mut depth = 0usize;
        let mut wraps_all = true;
        for (i, t) in tokens.iter().enumerate() {
            match t.kind {
                MTokKind::Open => depth += 1,
                MTokKind::Close => {
                    depth -= 1;
                    if depth == 0 && i < tokens.len() - 1 {
                        wraps_all = false;
                        break;
                    }
                }
                _ => {}
            }
        }
        if wraps_all {
            let inner = &tokens[1..tokens.len() - 1];
            let comps = split_top_level(inner, &MTokKind::Comma);
            if comps.len() == 2 {
                let x_expr = MultiExpr {
                    root: parse_expr_slice(comps[0], src.len())?,
                    deg,
                };
                let y_expr = MultiExpr {
                    root: parse_expr_slice(comps[1], src.len())?,
                    deg,
                };
                let tb = extract_bounds(&domain, "t", deg);
                return Ok(ParsedItem::Parametric2D {
                    x_expr,
                    y_expr,
                    domain,
                    t_min: tb
                        .and_then(|(a, _)| a.is_finite().then_some(a))
                        .unwrap_or(0.0),
                    t_max: tb
                        .and_then(|(_, b)| b.is_finite().then_some(b))
                        .unwrap_or(2.0 * PI),
                });
            }
            if comps.len() == 3 {
                let x_expr = MultiExpr {
                    root: parse_expr_slice(comps[0], src.len())?,
                    deg,
                };
                let y_expr = MultiExpr {
                    root: parse_expr_slice(comps[1], src.len())?,
                    deg,
                };
                let z_expr = MultiExpr {
                    root: parse_expr_slice(comps[2], src.len())?,
                    deg,
                };
                let ub = extract_bounds(&domain, "u", deg);
                let vb = extract_bounds(&domain, "v", deg);
                return Ok(ParsedItem::Parametric3D {
                    x_expr,
                    y_expr,
                    z_expr,
                    domain,
                    u_min: ub
                        .and_then(|(a, _)| a.is_finite().then_some(a))
                        .unwrap_or(0.0),
                    u_max: ub
                        .and_then(|(_, b)| b.is_finite().then_some(b))
                        .unwrap_or(2.0 * PI),
                    v_min: vb
                        .and_then(|(a, _)| a.is_finite().then_some(a))
                        .unwrap_or(0.0),
                    v_max: vb
                        .and_then(|(_, b)| b.is_finite().then_some(b))
                        .unwrap_or(2.0 * PI),
                });
            }
        }
    }

    // Check top-level comparison / equation (`=`, `<`, `<=`, `>`, `>=`)
    let mut depth = 0usize;
    let mut cmp_pos = None;
    for (i, t) in tokens.iter().enumerate() {
        match t.kind {
            MTokKind::Open | MTokKind::LBrace => depth += 1,
            MTokKind::Close | MTokKind::RBrace => depth = depth.saturating_sub(1),
            MTokKind::Cmp(op) if depth == 0 => {
                cmp_pos = Some((i, op));
                break;
            }
            _ => {}
        }
    }

    if let Some((ci, op)) = cmp_pos {
        let lhs = parse_expr_slice(&tokens[..ci], tokens[ci].at)?;
        let rhs = parse_expr_slice(&tokens[ci + 1..], src.len())?;

        if op != CmpOp::Eq {
            let diff = MNode::Bin('-', Box::new(lhs), Box::new(rhs));
            return Ok(ParsedItem::Inequality2D {
                diff: MultiExpr { root: diff, deg },
                op,
                domain,
            });
        }

        // Equation `lhs = rhs`
        if matches!(&lhs, MNode::Var(v) if v == "z") && !has_var(&rhs, "z") {
            return Ok(ParsedItem::Explicit3D {
                expr: MultiExpr { root: rhs, deg },
                domain,
            });
        }
        if matches!(&lhs, MNode::Var(v) if v == "y")
            && !has_var(&rhs, "y")
            && !has_var(&rhs, "z")
            && !is_3d
        {
            return Ok(ParsedItem::Explicit2D {
                expr: MultiExpr { root: rhs, deg },
                domain,
            });
        }
        if matches!(&lhs, MNode::Var(v) if v == "r") && !has_var(&rhs, "r") {
            let tb = extract_bounds(&domain, "theta", deg);
            let theta_min = tb
                .and_then(|(a, _)| a.is_finite().then_some(a))
                .unwrap_or(0.0);
            let theta_max = tb
                .and_then(|(_, b)| b.is_finite().then_some(b))
                .unwrap_or(2.0 * PI);
            if is_3d || has_var(&rhs, "z") {
                let zb = extract_bounds(&domain, "z", deg);
                return Ok(ParsedItem::Cylindrical {
                    expr: MultiExpr { root: rhs, deg },
                    domain,
                    theta_min,
                    theta_max,
                    z_bounds: zb,
                });
            }
            return Ok(ParsedItem::Polar {
                expr: MultiExpr { root: rhs, deg },
                domain,
                theta_min,
                theta_max,
            });
        }

        let diff = MNode::Bin('-', Box::new(lhs), Box::new(rhs));
        if is_3d || has_var(&diff, "z") {
            return Ok(ParsedItem::Implicit3D {
                diff: MultiExpr { root: diff, deg },
                domain,
            });
        }
        return Ok(ParsedItem::Implicit2D {
            diff: MultiExpr { root: diff, deg },
            domain,
        });
    }

    // Bare expression (no `=`)
    let root = parse_expr_slice(tokens, src.len())?;
    if is_3d || has_var(&root, "y") {
        Ok(ParsedItem::Explicit3D {
            expr: MultiExpr { root, deg },
            domain,
        })
    } else {
        Ok(ParsedItem::Explicit2D {
            expr: MultiExpr { root, deg },
            domain,
        })
    }
}

// 12-point Gauss-Legendre quadrature nodes & weights on [-1, 1]
const GL_X: [f64; 12] = [
    -0.9815606342467192,
    -0.9041172563704749,
    -0.7699026741943047,
    -0.5873179542866175,
    -0.3678314989981802,
    -0.1252334085114689,
    0.1252334085114689,
    0.3678314989981802,
    0.5873179542866175,
    0.7699026741943047,
    0.9041172563704749,
    0.9815606342467192,
];
const GL_W: [f64; 12] = [
    0.04717533638651183,
    0.10693932599531843,
    0.16007832854334622,
    0.20316742672306592,
    0.2334925365383548,
    0.24914704581340277,
    0.24914704581340277,
    0.2334925365383548,
    0.20316742672306592,
    0.16007832854334622,
    0.10693932599531843,
    0.04717533638651183,
];

fn mpow(a: f64, b: f64) -> f64 {
    if b.is_nan() || (b.is_infinite() && libm::fabs(a) == 1.0) {
        return f64::NAN;
    }
    libm::pow(a, b)
}

fn is_int(n: f64) -> bool {
    n.is_finite() && libm::trunc(n) == n
}

const LANCZOS: [f64; 9] = [
    0.9999999999998099,
    676.5203681218851,
    -1259.1392167224028,
    771.3234287776531,
    -176.6150291621406,
    12.507343278686905,
    -0.13857109526572012,
    9.984369578019572e-6,
    1.5056327351493116e-7,
];

fn gamma(z: f64) -> f64 {
    if z < 0.5 {
        return PI / (libm::sin(PI * z) * gamma(1.0 - z));
    }
    let z = z - 1.0;
    let mut a = LANCZOS[0];
    let t = z + 7.5;
    for (i, c) in LANCZOS.iter().enumerate().skip(1) {
        a += c / (z + i as f64);
    }
    libm::sqrt(2.0 * PI) * mpow(t, z + 0.5) * libm::exp(-t) * a
}

fn factorial(n: f64) -> f64 {
    if is_int(n) {
        if n < 0.0 {
            return f64::NAN;
        }
        if n > 170.0 {
            return f64::INFINITY;
        }
        let mut p = 1.0;
        let mut i = 2.0;
        while i <= n {
            p *= i;
            i += 1.0;
        }
        return p;
    }
    gamma(n + 1.0)
}

fn eval_clauses(clauses: &[Clause], deg: bool, env: &BTreeMap<String, f64>) -> bool {
    for c in clauses {
        let l = eval_node(&c.left, deg, env);
        let r = eval_node(&c.right, deg, env);
        if !l.is_finite() || !r.is_finite() {
            return false;
        }
        let ok = match c.op {
            CmpOp::Lt => l < r,
            CmpOp::Le => l <= r,
            CmpOp::Gt => l > r,
            CmpOp::Ge => l >= r,
            CmpOp::Eq => libm::fabs(l - r) <= 1e-9,
        };
        if !ok {
            return false;
        }
    }
    true
}

pub fn domain_ok(clauses: &[Clause], deg: bool, env: &BTreeMap<String, f64>) -> bool {
    clauses.is_empty() || eval_clauses(clauses, deg, env)
}

pub fn eval_node(node: &MNode, deg: bool, env: &BTreeMap<String, f64>) -> f64 {
    match node {
        MNode::Num(v) => *v,
        MNode::Var(name) => env.get(name).copied().unwrap_or(f64::NAN),
        MNode::Neg(a) => -eval_node(a, deg, env),
        MNode::Fact(a) => factorial(eval_node(a, deg, env)),
        MNode::Bin(op, l, r) => {
            let a = eval_node(l, deg, env);
            let b = eval_node(r, deg, env);
            match op {
                '+' => a + b,
                '-' => a - b,
                '*' => a * b,
                '/' => a / b,
                _ => mpow(a, b),
            }
        }
        MNode::Call1(f, a) => {
            let v = eval_node(a, deg, env);
            let tin = if deg { v * DEG } else { v };
            let tout = |r: f64| if deg { r / DEG } else { r };
            match f {
                MultiFunc1::Sin => libm::sin(tin),
                MultiFunc1::Cos => libm::cos(tin),
                MultiFunc1::Tan => libm::tan(tin),
                MultiFunc1::Asin => tout(libm::asin(v)),
                MultiFunc1::Acos => tout(libm::acos(v)),
                MultiFunc1::Atan => tout(libm::atan(v)),
                MultiFunc1::Sinh => libm::sinh(v),
                MultiFunc1::Cosh => libm::cosh(v),
                MultiFunc1::Tanh => libm::tanh(v),
                MultiFunc1::Ln => libm::log(v),
                MultiFunc1::Log => libm::log10(v),
                MultiFunc1::Exp => libm::exp(v),
                MultiFunc1::Sqrt => libm::sqrt(v),
                MultiFunc1::Abs => libm::fabs(v),
                MultiFunc1::Floor => libm::floor(v),
                MultiFunc1::Ceil => libm::ceil(v),
                MultiFunc1::Round => libm::round(v),
                MultiFunc1::Sign => {
                    if v > 0.0 {
                        1.0
                    } else if v < 0.0 {
                        -1.0
                    } else {
                        0.0
                    }
                }
            }
        }
        MNode::Call2(f, l, r) => {
            let a = eval_node(l, deg, env);
            let b = eval_node(r, deg, env);
            match f {
                MultiFunc2::Root => {
                    if b < 0.0 && is_int(a) && a % 2.0 != 0.0 {
                        -mpow(-b, 1.0 / a)
                    } else {
                        mpow(b, 1.0 / a)
                    }
                }
                MultiFunc2::Min => libm::fmin(a, b),
                MultiFunc2::Max => libm::fmax(a, b),
                MultiFunc2::Mod => {
                    if b == 0.0 {
                        f64::NAN
                    } else {
                        ((a % b) + b) % b
                    }
                }
                MultiFunc2::Atan2 => {
                    let r = libm::atan2(a, b);
                    if deg {
                        r / DEG
                    } else {
                        r
                    }
                }
            }
        }
        MNode::Deriv(body) => {
            let x = env.get("x").copied().unwrap_or(0.0);
            let h = 1e-5;
            let mut e = env.clone();
            e.insert("x".into(), x + h);
            let f_hi = eval_node(body, deg, &e);
            e.insert("x".into(), x - h);
            let f_lo = eval_node(body, deg, &e);
            (f_hi - f_lo) / (2.0 * h)
        }
        MNode::Integral(body, lo, hi) => {
            let a = eval_node(lo, deg, env);
            let b = eval_node(hi, deg, env);
            if !a.is_finite() || !b.is_finite() {
                return f64::NAN;
            }
            let half = 0.5 * (b - a);
            let mid = 0.5 * (b + a);
            let mut e = env.clone();
            let mut sum = 0.0;
            for i in 0..12 {
                e.insert("x".into(), mid + half * GL_X[i]);
                sum += GL_W[i] * eval_node(body, deg, &e);
            }
            half * sum
        }
        MNode::Piecewise(branches) => {
            for b in branches {
                match &b.cond {
                    None => return eval_node(&b.expr, deg, env),
                    Some(c) if eval_clauses(c, deg, env) => return eval_node(&b.expr, deg, env),
                    _ => {}
                }
            }
            f64::NAN
        }
    }
}

impl MultiExpr {
    pub fn eval(&self, env: &BTreeMap<String, f64>) -> f64 {
        eval_node(&self.root, self.deg, env)
    }
}
