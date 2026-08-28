use rust_decimal::{Decimal, MathematicalOps, prelude::ToPrimitive};

use crate::vm::errors::VmError;

pub fn add(args: Vec<Decimal>) -> Result<Decimal, VmError> {
    checked_fold(args)
}

pub fn multiply(args: Vec<Decimal>) -> Result<Decimal, VmError> {
    let mut acc = Decimal::ONE;
    for a in args {
        acc = acc
            .checked_mul(a)
            .ok_or_else(|| VmError::Overflow("Multiplication overflow: result out of Decimal range".to_string()))?;
    }
    Ok(acc)
}

fn checked_fold(args: Vec<Decimal>) -> Result<Decimal, VmError> {
    let mut acc = Decimal::ZERO;
    for a in args {
        acc = acc
            .checked_add(a)
            .ok_or_else(|| VmError::Overflow("Addition overflow: result out of Decimal range".to_string()))?;
    }
    Ok(acc)
}

pub fn sum(args: Vec<Decimal>) -> Result<Decimal, VmError> {
    Ok(checked_fold(args)?)
}

pub fn average(args: Vec<Decimal>) -> Result<Decimal, VmError> {
    if args.is_empty() {
        return Err(VmError::InvalidArgumentCount {
            expected: 1,
            got: 0,
        });
    }
    let len = args.len();
    let sum = checked_fold(args)?;
    sum.checked_div(Decimal::from(len))
        .ok_or_else(|| VmError::Overflow("Division overflow: result out of Decimal range".to_string()))
}

pub fn max(args: Vec<Decimal>) -> Result<Decimal, VmError> {
    if args.is_empty() {
        return Err(VmError::InvalidArgumentCount {
            expected: 1,
            got: 0,
        });
    }
    Ok(*args.iter().max().unwrap())
}

pub fn round(args: Vec<Decimal>) -> Result<Decimal, VmError> {
    match args.len() {
        1 => Ok(args[0].round()),
        2 => Ok(args[0].round_dp(args[1].to_u32().ok_or_else(|| {
            VmError::InvalidDecimalConversion(format!("Cannot convert {} to u32", args[1]))
        })?)),
        _ => Err(VmError::InvalidArgumentCount {
            expected: 1,
            got: args.len(),
        }),
    }
}

// pub fn power(args: Vec<Decimal>) -> Result<Decimal, VmError> {
//     match args.len() {
//         2 => {
//             if args[1] > Decimal::from(1000) {
//                 return Err(VmError::RuntimeError(
//                     "Exponent too large (max 1000)".to_string(),
//                 ));
//             }
//             Ok(args[0].powd(args[1]))
//         }
//         _ => Err(VmError::InvalidArgumentCount {
//             expected: 2,
//             got: args.len(),
//         }),
//     }
// }

pub fn sqrt(args: Vec<Decimal>) -> Result<Decimal, VmError> {
    if args.len() != 1 {
        return Err(VmError::InvalidArgumentCount {
            expected: 1,
            got: args.len(),
        });
    }

    args[0].sqrt().ok_or_else(|| {
        VmError::RuntimeError(format!(
            "Cannot calculate square root of negative number: {}",
            args[0]
        ))
    })
}

pub fn min(args: Vec<Decimal>) -> Result<Decimal, VmError> {
    if args.is_empty() {
        return Err(VmError::InvalidArgumentCount {
            expected: 1,
            got: 0,
        });
    }
    Ok(*args.iter().min().unwrap())
}

pub fn abs(args: Vec<Decimal>) -> Result<Decimal, VmError> {
    if args.len() != 1 {
        return Err(VmError::InvalidArgumentCount {
            expected: 1,
            got: args.len(),
        });
    }
    Ok(args[0].abs())
}

pub fn floor(args: Vec<Decimal>) -> Result<Decimal, VmError> {
    if args.len() != 1 {
        return Err(VmError::InvalidArgumentCount {
            expected: 1,
            got: args.len(),
        });
    }
    Ok(args[0].floor())
}

pub fn ceil(args: Vec<Decimal>) -> Result<Decimal, VmError> {
    if args.len() != 1 {
        return Err(VmError::InvalidArgumentCount {
            expected: 1,
            got: args.len(),
        });
    }
    Ok(args[0].ceil())
}
