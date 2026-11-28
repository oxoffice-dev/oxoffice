//! Math: rounding, powers, remainders, products, `RAND`.

use oxoffice_xlsx_formula::{BinaryOp, ErrorValue};

use super::{eager, finite, number_or};
use crate::eval::apply;
use crate::registry::{Arg, ArgKind::*, Body, Env, FunctionDef, Registry};
use crate::value::{Value, fifteen_digits};

pub(super) fn register(registry: &mut Registry) {
    eager(registry, ("ABS", 1, 1), &[Number], |_, a| {
        finite(num(a, 0).abs())
    });
    eager(registry, ("INT", 1, 1), &[Number], |_, a| {
        finite(num(a, 0).floor())
    });
    eager(registry, ("SQRT", 1, 1), &[Number], |_, a| {
        let n = num(a, 0);
        if n < 0.0 {
            Value::Error(ErrorValue::Num)
        } else {
            finite(n.sqrt())
        }
    });
    eager(registry, ("POWER", 2, 2), &[Number, Number], |env, a| {
        let (x, y) = (num(a, 0), num(a, 1));
        // An odd root of a negative number: POWER(-8,1/3) is -2.
        if x < 0.0 && y != 0.0 && y.fract() != 0.0 {
            let n = (1.0 / y).round();
            if n % 2.0 != 0.0 && ((1.0 / y) - n).abs() < 1e-9 {
                return finite(-(-x).powf(y));
            }
        }
        apply(
            BinaryOp::Pow,
            &Value::Number(num(a, 0)),
            &Value::Number(num(a, 1)),
            env.date_system,
        )
    });
    eager(registry, ("MOD", 2, 2), &[Number, Number], |_, a| {
        let (n, d) = (num(a, 0), num(a, 1));
        if d == 0.0 {
            return Value::Error(ErrorValue::DivZero);
        }
        if (n / d).abs() >= 281_474_976_710_656.0 {
            return Value::Error(ErrorValue::Num);
        }
        let mut r = n % d;
        if r != 0.0 && (r < 0.0) != (d < 0.0) {
            r += d;
        }
        finite(r)
    });
    eager(registry, ("CEILING", 2, 2), &[Number, Number], |_, a| {
        let (n, sig) = (num(a, 0), num(a, 1));
        if sig == 0.0 {
            return Value::Number(0.0);
        }
        if n > 0.0 && sig < 0.0 {
            return Value::Error(ErrorValue::Num);
        }
        finite(fifteen_digits(fifteen_digits(n / sig).ceil() * sig))
    });
    eager(registry, ("FLOOR", 2, 2), &[Number, Number], |_, a| {
        let (n, sig) = (num(a, 0), num(a, 1));
        if sig == 0.0 {
            return Value::Error(ErrorValue::DivZero);
        }
        if n > 0.0 && sig < 0.0 {
            return Value::Error(ErrorValue::Num);
        }
        finite(fifteen_digits(fifteen_digits(n / sig).floor() * sig))
    });
    eager(registry, ("ROUND", 2, 2), &[Number, Number], |_, a| {
        round(num(a, 0), num(a, 1), Rounding::Nearest)
    });
    eager(registry, ("ROUNDDOWN", 2, 2), &[Number, Number], |_, a| {
        round(num(a, 0), num(a, 1), Rounding::TowardZero)
    });
    eager(registry, ("ROUNDUP", 2, 2), &[Number, Number], |_, a| {
        round(num(a, 0), num(a, 1), Rounding::AwayFromZero)
    });
    eager(registry, ("TRUNC", 1, 2), &[Number, Number], |_, a| {
        round(num(a, 0), number_or(a, 1, 0.0), Rounding::TowardZero)
    });
    eager(registry, ("PRODUCT", 1, 255), &[Range], |env, a| {
        super::aggregate::fold_product(env, a)
    });
    registry.add(FunctionDef {
        name: "RAND",
        min: 0,
        max: 0,
        args: &[],
        volatile: true,
        dynamic: false,
        body: Body::Eager(|env: &Env, _| Value::Number(env.random())),
    });
}

fn num(args: &[Arg], at: usize) -> f64 {
    match args.get(at) {
        Some(Arg::Number(number)) => *number,
        _ => 0.0,
    }
}

#[derive(Clone, Copy)]
enum Rounding {
    /// Half away from zero.
    Nearest,
    TowardZero,
    AwayFromZero,
}

/// `ROUND` and its kin on the number's 15 significant digits: `ROUND(2.675,2)`
/// is 2.68. `digits` is cut toward zero.
fn round(number: f64, digits: f64, mode: Rounding) -> Value {
    let digits = digits.trunc();
    if digits > 308.0 {
        return Value::Number(number);
    }
    if digits < -308.0 {
        return Value::Number(0.0);
    }
    let factor = 10f64.powi(digits.abs() as i32);
    let scaled = if digits >= 0.0 {
        number * factor
    } else {
        number / factor
    };
    if !scaled.is_finite() {
        return Value::Number(number);
    }
    let magnitude = fifteen_digits(scaled).abs();
    let rounded = match mode {
        Rounding::Nearest => magnitude.round(),
        Rounding::TowardZero => magnitude.floor(),
        Rounding::AwayFromZero => magnitude.ceil(),
    }
    .copysign(number);
    finite(if digits >= 0.0 {
        rounded / factor
    } else {
        rounded * factor
    })
}
