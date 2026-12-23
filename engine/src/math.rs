pub const OPS: &[&str] = &[
    "index", "u", "add", "sub", "mul", "div", "pow", "min", "max", "mod", "sin", "cos", "abs",
    "sqrt", "neg", "exp", "log", "floor", "fract", "atan2", "mix", "clamp", "lt", "select",
];


#[cfg(not(feature = "libm"))]
mod f {
    pub fn sin(x: f64) -> f64 { x.sin() }
    pub fn cos(x: f64) -> f64 { x.cos() }
    pub fn exp(x: f64) -> f64 { x.exp() }
    pub fn log(x: f64) -> f64 { x.ln() }
    pub fn pow(x: f64, y: f64) -> f64 { x.powf(y) }
    pub fn atan2(y: f64, x: f64) -> f64 { y.atan2(x) }
}
#[cfg(feature = "libm")]
use libm as f;

pub fn arity(op: &str) -> Option<usize> {
    Some(match op {
        "index" | "u" => 0,
        "sin" | "cos" | "abs" | "sqrt" | "neg" | "exp" | "log" | "floor" | "fract" => 1,
        "mix" | "clamp" | "select" => 3,
        _ if OPS.contains(&op) => 2,
        _ => return None,
    })
}

fn map1(out: &mut [f64], a: &[f64], f: impl Fn(f64) -> f64) {
    for (o, x) in out.iter_mut().zip(a) {
        *o = f(*x);
    }
}

/// An operand: a full vector, or one scalar broadcast to every index.
#[derive(Clone, Copy)]
struct Lane<'a> {
    xs: &'a [f64],
    scalar: bool,
}

impl<'a> Lane<'a> {
    fn new(xs: &'a [f64], n: usize) -> Self {
        let scalar = xs.len() == 1;
        Lane { xs: if scalar { xs } else { &xs[..n] }, scalar }
    }
    #[inline(always)]
    fn at(self, i: usize) -> f64 {
        if self.scalar { self.xs[0] } else { self.xs[i] }
    }
}

fn map2(out: &mut [f64], a: &[f64], b: &[f64], f: impl Fn(f64, f64) -> f64) {
    let n = out.len();
    let (a, b) = (Lane::new(a, n), Lane::new(b, n));
    for i in 0..n {
        out[i] = f(a.at(i), b.at(i));
    }
}

fn map3(out: &mut [f64], [a, b, c]: [&[f64]; 3], f: impl Fn(f64, f64, f64) -> f64) {
    let n = out.len();
    let (a, b, c) = (Lane::new(a, n), Lane::new(b, n), Lane::new(c, n));
    for i in 0..n {
        out[i] = f(a.at(i), b.at(i), c.at(i));
    }
}

fn modulo(a: f64, b: f64) -> f64 {
    if b < 0.0 { -(-a).rem_euclid(b) } else { a.rem_euclid(b) }
}

/// Scalars stay scalar unless paired with a vector. `u` is zero for a singleton.
/// Inputs are finite: every buffer passed the check at the end of this function.
pub fn evaluate(op: &str, args: &[&[f64]], size: usize, out: &mut Vec<f64>) -> Result<(), String> {
    out.resize(args.iter().map(|a| a.len()).max().unwrap_or(size), 0.0);
    match (op, args) {
        ("index", _) => out.iter_mut().enumerate().for_each(|(i, o)| *o = i as f64),
        ("u", _) => {
            let last = size.saturating_sub(1).max(1) as f64;
            out.iter_mut().enumerate().for_each(|(i, o)| *o = i as f64 / last);
        }
        ("sin", [a]) => map1(out, a, f::sin),
        ("cos", [a]) => map1(out, a, f::cos),
        ("abs", [a]) => map1(out, a, f64::abs),
        ("sqrt", [a]) => map1(out, a, f64::sqrt),
        ("neg", [a]) => map1(out, a, |x| -x),
        ("exp", [a]) => map1(out, a, f::exp),
        ("log", [a]) => map1(out, a, f::log),
        ("floor", [a]) => map1(out, a, f64::floor),
        ("fract", [a]) => map1(out, a, |x| x - x.floor()),
        ("add", [a, b]) => map2(out, a, b, |x, y| x + y),
        ("sub", [a, b]) => map2(out, a, b, |x, y| x - y),
        ("mul", [a, b]) => map2(out, a, b, |x, y| x * y),
        ("div", [a, b]) => map2(out, a, b, |x, y| x / y),
        ("pow", [a, b]) => map2(out, a, b, f::pow),
        ("min", [a, b]) => map2(out, a, b, f64::min),
        ("max", [a, b]) => map2(out, a, b, f64::max),
        ("mod", [a, b]) => map2(out, a, b, modulo),
        ("atan2", [a, b]) => map2(out, a, b, f::atan2),
        ("lt", [a, b]) => map2(out, a, b, |x, y| if x < y { 1.0 } else { 0.0 }),
        ("mix", [a, b, c]) => map3(out, [a, b, c], |x, y, t| x * (1.0 - t) + y * t),
        ("clamp", [a, b, c]) => map3(out, [a, b, c], |x, lo, hi| {
            if lo > hi { f64::NAN } else { x.clamp(lo, hi) }
        }),
        ("select", [a, b, c]) => map3(out, [a, b, c], |k, y, n| if k != 0.0 { y } else { n }),
        _ => return Err(format!("unknown operation or arity: {op}")),
    }
    if out.iter().fold(false, |bad, x| bad | !x.is_finite()) {
        let at = out.iter().position(|x| !x.is_finite()).unwrap();
        return Err(format!("{op}: non-finite result at index {at}"));
    }
    Ok(())
}
