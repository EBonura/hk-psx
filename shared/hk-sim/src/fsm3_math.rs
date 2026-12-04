//! HKFSM03 family 1: variables and arithmetic.
use crate::fsm3::{r_stateless, Ctx, R_CONT};
use hk_format::fsm3::ops::math;
use psx_math::int32::mul_shr_i32;

#[inline(never)]
pub fn entry(c: &mut Ctx<'_, '_>, op: u8) -> u16 {
    if op == math::SET_BOOL_VALUE {
        // SetBoolValue [variable, value]
        let v = c.bit(1);
        c.set_bit(0, v);
    } else if op == math::SET_FLOAT_VALUE {
        // SetFloatValue [variable, value]
        let v = c.fixed(1);
        c.set(0, v);
    } else if op == math::RANDOM_FLOAT {
        random_float(c);
    } else if op == math::BOOL_FLIP {
        // BoolFlip [boolVariable]: it always finishes on entry (the action has no everyFrame).
        let v = c.bit(0);
        c.set_bit(0, !v);
        return crate::fsm3::R_FIN;
    } else if op == math::BOOL_FLIP_EVERY_FRAME {
        // BoolFlipEveryFrame [boolVariable]: flips on entry and, with everyFrame, every update.
        let v = c.bit(0);
        c.set_bit(0, !v);
    } else if op == math::SET_VECTOR2_XY {
        set_vector2_xy(c);
    } else if op == math::SET_FLOAT_VALUE_V2 {
        // SetFloatValueV2 [floatVariable, floatValue, activeBool]: SetFloatValue while `activeBool` is None or true.
        if c.is_none(2) || c.bit(2) {
            let v = c.fixed(1);
            c.set(0, v);
        }
    } else if op == math::GET_VECTOR3_XYZ {
        // GetVector3XYZ [vector3Variable, storeX, storeY, storeZ]: each store that names a variable takes its component.
        if !c.is_none(0) {
            for k in 0..3u8 {
                if !c.is_none(1 + k) {
                    let v = c.comp(0, k);
                    c.set(1 + k, v);
                }
            }
        }
    } else if op == math::GET_VECTOR2_XY {
        // GetVector2XY [vector2Variable, storeX, storeY]: each store that names a variable takes its component.
        if !c.is_none(0) {
            for k in 0..2u8 {
                if !c.is_none(1 + k) {
                    let v = c.comp(0, k);
                    c.set(1 + k, v);
                }
            }
        }
    } else if op == math::VECTOR3_MULTIPLY {
        // Vector3Multiply [vector3Variable, multiplyBy]
        let k = c.fixed(1);
        for i in 0..3u8 {
            let v = mul_shr_i32(c.comp(0, i), k, 16);
            c.set_comp(0, i, v);
        }
    } else if op == math::SET_VECTOR3_VALUE {
        // SetVector3Value [vector3Variable, vector3Value]
        for k in 0..3u8 {
            let v = c.comp(1, k);
            c.set_comp(0, k, v);
        }
    } else if op == math::RANDOM_INT {
        // RandomInt [min, max, storeResult, inclusiveMax]: Random.Range(min, max), or max + 1 with inclusiveMax. It always
        // finishes.
        let (lo, hi) = (c.int(0), c.int(1) + c.bit(3) as i32);
        let draw = (c.rand() >> 8) as i32;
        let v = if hi > lo { lo + mul_shr_i32(draw, hi - lo, 24) } else { lo };
        c.set(2, v);
        return crate::fsm3::R_FIN;
    } else if op == math::FLOAT_ADD {
        // FloatAdd [floatVariable, add, perSecond]: with perSecond, `add * Time.deltaTime`.
        let mut d = c.fixed(1);
        if c.bit(2) {
            d = psx_math::int32::mul_div_i32(d, c.env().dt_scaled, 60 << 16);
        }
        let v = c.fixed(0) + d;
        c.set(0, v);
    } else if op == math::FLOAT_ADD_V2 {
        // FloatAddV2 [floatVariable, add, perSecond, activeBool]: FloatAdd while `activeBool` is None or true (its everyFrame
        // runs in OnUpdate, or in OnFixedUpdate with fixedUpdate: the cooker's flags).
        if c.is_none(3) || c.bit(3) {
            let mut d = c.fixed(1);
            if c.bit(2) {
                d = psx_math::int32::mul_div_i32(d, c.env().dt_scaled, 60 << 16);
            }
            let v = c.fixed(0) + d;
            c.set(0, v);
        }
    } else if op == math::FLOAT_SUBTRACT {
        // FloatSubtract [floatVariable, subtract, perSecond]: with perSecond, `subtract * Time.deltaTime`.
        let mut d = c.fixed(1);
        if c.bit(2) {
            d = psx_math::int32::mul_div_i32(d, c.env().dt_scaled, 60 << 16);
        }
        let v = c.fixed(0) - d;
        c.set(0, v);
    } else if op == math::FLOAT_MULTIPLY {
        // FloatMultiply [floatVariable, multiplyBy]
        let v = mul_shr_i32(c.fixed(0), c.fixed(1), 16);
        c.set(0, v);
    } else if op == math::INT_ADD || op == math::INT_ADD_V2 {
        // IntAdd / IntAddV2 [intVariable, add]: IntAddV2's everyFrame runs in the fixed pass (OnFixedUpdate, IL).
        let v = c.int(0).wrapping_add(c.int(1));
        c.set(0, v);
    } else if op == math::SET_INT_VALUE {
        // SetIntValue [intVariable, intValue]
        let v = c.int(1);
        c.set(0, v);
    } else if op == math::SET_GAME_OBJECT {
        // SetGameObject [variable, gameObject]
        let h = c.obj(1);
        c.set_obj(0, h);
    } else if op == math::FLOAT_OPERATOR {
        float_operator(c);
    } else if op == math::FLOAT_DIVIDE {
        // FloatDivide [floatVariable, divideBy]: a zero divisor (an infinity in the original) leaves the variable.
        let d = c.fixed(1);
        if d != 0 {
            let v = psx_math::int32::mul_div_i32(c.fixed(0), 1 << 16, d);
            c.set(0, v);
        }
    } else if op == math::FLOAT_CLAMP {
        // FloatClamp [variable, min, max]
        let (lo, hi) = (c.fixed(1), c.fixed(2));
        let v = c.fixed(0).clamp(lo.min(hi), hi.max(lo));
        c.set(0, v);
    } else {
        return R_CONT;
    }
    r_stateless(c.flags)
}

/// RandomFloat [min, max, store]: min + (draw / 2^24) * (max - min), the draw being 24 random bits.
/// min <= max is the cook's to guarantee for literals.
#[inline(never)]
fn random_float(c: &mut Ctx<'_, '_>) {
    let (low, high) = (c.fixed(0), c.fixed(1));
    let draw = (c.rand() >> 8) as i32;
    let v = low + mul_shr_i32(draw, high - low, 24);
    #[cfg(feature = "trace")]
    let v = {
        let e = c.env();
        if e.forced_n > 0 {
            let f = e.forced_random[0];
            e.forced_random.copy_within(1.., 0);
            e.forced_n -= 1;
            f
        } else {
            v
        }
    };
    c.set(2, v);
}

/// SetVector2XY [vector2Variable, vector2Value, x, y]: the variable (a null one is left alone) takes the value if it is set,
/// then each component that is set.
#[inline(never)]
fn set_vector2_xy(c: &mut Ctx<'_, '_>) {
    if c.is_none(0) {
        return;
    }
    let mut v = [c.comp(0, 0), c.comp(0, 1)];
    if !c.is_none(1) {
        v = [c.comp(1, 0), c.comp(1, 1)];
    }
    for k in 0..2u8 {
        if !c.is_none(2 + k) {
            v[k as usize] = c.fixed(2 + k);
        }
    }
    c.set_comp(0, 0, v[0]);
    c.set_comp(0, 1, v[1]);
}

/// FloatOperator [float1, float2, operation, store]: Add, Subtract, Multiply, Divide, Min, Max (the enum's order). A zero
/// divisor stores 0.
#[inline(never)]
fn float_operator(c: &mut Ctx<'_, '_>) {
    let (x, y) = (c.fixed(0), c.fixed(1));
    let r = match c.int(2) {
        0 => x.wrapping_add(y),
        1 => x.wrapping_sub(y),
        2 => mul_shr_i32(x, y, 16),
        3 if y == 0 => 0,
        3 => psx_math::int32::mul_div_i32(x, 1 << 16, y),
        4 => x.min(y),
        _ => x.max(y),
    };
    c.set(3, r);
}
