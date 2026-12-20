pub const OPS: &[&str] = &[
    "index", "u", "add", "sub", "mul", "div", "pow", "min", "max", "mod", "sin", "cos", "abs",
    "sqrt", "neg", "exp", "log", "floor", "fract", "atan2", "mix", "clamp", "lt", "select",
];

type Kernel = fn([f64; 3]) -> f64;

const FUNCTIONS: &[(&str, usize, Kernel)] = &[
    ("add", 2, |[a, b, _]| a + b),
    ("sub", 2, |[a, b, _]| a - b),
    ("mul", 2, |[a, b, _]| a * b),
    ("div", 2, |[a, b, _]| a / b),
    ("pow", 2, |[a, b, _]| a.powf(b)),
    ("min", 2, |[a, b, _]| a.min(b)),
    ("max", 2, |[a, b, _]| a.max(b)),
    ("mod", 2, |[a, b, _]| {
        if b < 0.0 {
            -(-a).rem_euclid(b)
        } else {
            a.rem_euclid(b)
        }
    }),
    ("sin", 1, |[x, ..]| x.sin()),
    ("cos", 1, |[x, ..]| x.cos()),
    ("abs", 1, |[x, ..]| x.abs()),
    ("sqrt", 1, |[x, ..]| x.sqrt()),
    ("neg", 1, |[x, ..]| -x),
    ("exp", 1, |[x, ..]| x.exp()),
    ("log", 1, |[x, ..]| x.ln()),
    ("floor", 1, |[x, ..]| x.floor()),
    ("fract", 1, |[x, ..]| x - x.floor()),
    ("atan2", 2, |[y, x, _]| y.atan2(x)),
    ("mix", 3, |[a, b, t]| a * (1.0 - t) + b * t),
    (
        "clamp",
        3,
        |[x, lo, hi]| {
            if lo > hi { f64::NAN } else { x.clamp(lo, hi) }
        },
    ),
    ("lt", 2, |[a, b, _]| if a < b { 1.0 } else { 0.0 }),
    (
        "select",
        3,
        |[condition, yes, no]| {
            if condition != 0.0 { yes } else { no }
        },
    ),
];

fn function(op: &str) -> Option<(usize, Kernel)> {
    FUNCTIONS
        .iter()
        .find(|entry| entry.0 == op)
        .map(|&(_, n, f)| (n, f))
}

pub fn arity(op: &str) -> Option<usize> {
    match op {
        "index" | "u" => Some(0),
        _ => function(op).map(|(n, _)| n),
    }
}

fn output_len(op: &str, args: &[&[f64]], size: usize) -> Result<usize, String> {
    let n = arity(op).ok_or_else(|| format!("unknown operation: {op}"))?;
    if args.len() != n {
        return Err(format!("{op} expects {n} arguments, got {}", args.len()));
    }
    let len = args.iter().map(|arg| arg.len()).max().unwrap_or(size);
    for arg in args {
        if arg.len() != 1 && (arg.len() != size || arg.len() != len) {
            return Err(format!(
                "{op}: cannot broadcast length {} to {len} (size {size})",
                arg.len()
            ));
        }
        if arg.iter().any(|x| !x.is_finite()) {
            return Err(format!("{op}: non-finite input"));
        }
    }
    Ok(len)
}

/// Scalars stay scalar unless paired with a vector. `u` is zero for a singleton.
pub fn evaluate(op: &str, args: &[&[f64]], size: usize) -> Result<Vec<f64>, String> {
    let len = output_len(op, args, size)?;
    let mut out = Vec::new();
    out.try_reserve_exact(len)
        .map_err(|e| format!("{op}: {e}"))?;
    let Some((_, apply)) = function(op) else {
        let denominator = if op == "u" {
            size.saturating_sub(1).max(1)
        } else {
            1
        };
        out.extend((0..size).map(|i| i as f64 / denominator as f64));
        return Ok(out);
    };
    for i in 0..len {
        let mut values = [0.0; 3];
        for (slot, arg) in values.iter_mut().zip(args) {
            *slot = if arg.len() == 1 { arg[0] } else { arg[i] };
        }
        let value = apply(values);
        if !value.is_finite() {
            return Err(format!("{op}: non-finite result at index {i}"));
        }
        out.push(value);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovery_and_arity() {
        assert_eq!(OPS.len(), FUNCTIONS.len() + 2);
        for op in OPS {
            let n = arity(op).unwrap();
            let args = vec![&[1.0][..]; n];
            assert!(evaluate(op, &args, 1).is_ok(), "{op}");
            assert!(evaluate(op, &vec![&[1.0][..]; n + 1], 1).is_err());
        }
        assert_eq!(arity("unknown"), None);
        assert!(evaluate("unknown", &[], 1).is_err());
        assert!(evaluate("add", &[&[1.0]], 2).is_err());
    }

    #[test]
    fn generators() {
        assert_eq!(evaluate("index", &[], 3).unwrap(), [0., 1., 2.]);
        assert_eq!(evaluate("u", &[], 3).unwrap(), [0., 0.5, 1.]);
        assert_eq!(evaluate("u", &[], 1).unwrap(), [0.]);
        assert!(evaluate("u", &[], 0).unwrap().is_empty());
        assert!(evaluate("index", &[], usize::MAX).is_err());
    }

    #[test]
    fn broadcasts_only_as_needed() {
        assert_eq!(evaluate("add", &[&[1.], &[2.]], 3).unwrap(), [3.]);
        assert_eq!(
            evaluate("mix", &[&[2.], &[6.], &[0., 0.5, 1.]], 3).unwrap(),
            [2., 4., 6.]
        );
        let mask = evaluate("lt", &[&[1., 2.], &[2.]], 2).unwrap();
        assert_eq!(
            evaluate("select", &[&mask, &[3.], &[4.]], 2).unwrap(),
            [3., 4.]
        );
        assert!(evaluate("neg", &[&[]], 0).unwrap().is_empty());
        assert!(evaluate("add", &[&[], &[1.]], 0).is_err());
        assert!(evaluate("abs", &[&[1., 2.]], 3).is_err());
    }

    #[test]
    fn modulo_preserves_small_remainders_and_follows_divisor_sign() {
        assert_eq!(
            evaluate("mod", &[&[1e20, -5., 5.], &[3., 3., -3.]], 3).unwrap(),
            [1., 1., -1.]
        );
        assert!(evaluate("mod", &[&[1.], &[0.]], 1).is_err());
    }

    #[test]
    fn rejects_invalid_numbers_and_bounds() {
        assert!(evaluate("min", &[&[f64::NAN], &[1.]], 1).is_err());
        assert!(evaluate("div", &[&[1.], &[1., 0.]], 2).is_err());
        assert!(evaluate("sqrt", &[&[-1.]], 1).is_err());
        assert!(evaluate("exp", &[&[1000.]], 1).is_err());
        assert!(evaluate("clamp", &[&[0.], &[2.], &[1.]], 1).is_err());
    }
}
