//! Particles and their emitters.

use apica_common::bytecodes::BuiltinFunctionBytecode;
use apica_common::constants::errors;
use apica_common::constants::graphics::particles::{
    PARTICLE_CONFIG_FIELDS, PARTICLE_CONFIG_STRUCT_NAME,
};
use apica_common::operations::builtins::functions::{
    arg, extract_color, extract_f64, extract_u64, uint_value,
};
use apica_common::results::{Element, OperationResult, Signal};
use apica_common::values::{StructValue, Value};
use crate::host::Host;
use crate::host::render::particles::{Emitter, MAX_EMITTERS, ParticleSettings};
use super::arguments::{finite, invalid, length, null, uint};

/// Bursts of particles.
pub(super) fn particle_functions(
    bytecode: BuiltinFunctionBytecode,
    args: &[Element],
    host: &mut dyn Host,
) -> OperationResult {
    use BuiltinFunctionBytecode as B;
    match bytecode {

        B::ParticleConfig => Ok(Element::init(Value::Struct(Box::new(StructValue {
            name: PARTICLE_CONFIG_STRUCT_NAME.into(),
            fields: Some(PARTICLE_CONFIG_FIELDS.iter().map(|field| (field.name.into(), field.default_value())).collect()),
        })))),
        B::EmitParticles => {
            let name = "EmitParticles";
            let x = extract_f64(arg(args, 0, name)?, name)?;
            let y = extract_f64(arg(args, 1, name)?, name)?;
            if !(x.is_finite() && y.is_finite()) {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Invalid position in `APICA::{name}`: expected finite numbers"),
                ));
            }
            let settings = particle_settings(arg(args, 2, name)?, name)?;
            host.emit_particles((x, y), &settings);
            Ok(Element::init(Value::Null))
        }
        B::DrawParticles => {
            host.draw_particles();
            Ok(Element::init(Value::Null))
        }
        B::ClearParticles => {
            host.clear_particles();
            Ok(Element::init(Value::Null))
        }
        B::GetParticleCount => uint_value(host.particle_count() as u64),
        _ => unreachable!("routed by the caller"),
    }
}

/// The settings held by an instance of `APICA::ParticleConfig`, checked.
pub(crate) fn particle_settings(config: &Element, func_name: &str) -> Result<ParticleSettings, Signal> {
    let invalid = |reason: String| {
        Signal::error(errors::ARGUMENT_ERROR, format!("Invalid particles in `APICA::{func_name}`: {reason}"))
    };
    let Value::Struct(config) = &config.value else {
        return Err(invalid("expected a configuration".to_string()));
    };
    let Some(fields) = &config.fields else {
        return Err(invalid("the configuration is null".to_string()));
    };
    let field = |name: &str| {
        fields
            .iter()
            .find(|(field, _)| **field == *name)
            .map(|(_, value)| Element::init(value.clone()))
            .ok_or_else(|| invalid(format!("`{name}` is missing")))
    };
    let number = |name: &str| {
        let value = extract_f64(&field(name)?, func_name)?;
        if value.is_finite() { Ok(value) } else { Err(invalid(format!("`{name}` must be a finite number"))) }
    };
    let length = |name: &str| {
        let value = number(name)?;
        if value < 0.0 { Err(invalid(format!("`{name}` cannot be negative, got {value}"))) } else { Ok(value) }
    };
    // `min` and `max` in any order.
    let range = |name: &str| {
        let (a, b) = (length(&format!("{name}_min"))?, length(&format!("{name}_max"))?);
        Ok::<_, Signal>((a.min(b), a.max(b)))
    };
    Ok(ParticleSettings {
        count: extract_u64(&field("count")?, func_name)?,
        life: range("life")?,
        speed: range("speed")?,
        angle: number("angle")?,
        spread: number("spread")?,
        gravity: number("gravity")?,
        size: (length("size_start")?, length("size_end")?),
        color: (
            extract_color(&field("color_start")?, func_name)?,
            extract_color(&field("color_end")?, func_name)?,
        ),
        sprite: match extract_u64(&field("spritesheet")?, func_name)? {
            0 => None,
            sheet => Some((sheet, extract_u64(&field("frame")?, func_name)?)),
        },
        spin: {
            // `min` and `max` in any order, any sign.
            let (a, b) = (number("spin_min")?, number("spin_max")?);
            (a.min(b), a.max(b))
        },
    })
}

/// Emitters of particles.
pub(super) fn emitter_functions(bytecode: BuiltinFunctionBytecode, args: &[Element], host: &mut dyn Host) -> OperationResult {
    use BuiltinFunctionBytecode as B;
    let name = &format!("{bytecode:?}");
    match bytecode {
        B::CreateEmitter => {
            let settings = particle_settings(arg(args, 0, name)?, name)?;
            let (x, y) = (finite(args, 1, "x", name)?, finite(args, 2, "y", name)?);
            let rate = length(args, 3, "rate", name)?;
            if host.particles_mut().emitters.len() >= MAX_EMITTERS {
                return Err(invalid("call", format!("too many emitters (at most {MAX_EMITTERS}): stop some with `APICA::StopEmitter`"), name));
            }
            let id = host.alloc_id();
            host.particles_mut().emitters.insert(id, Emitter::new(settings, (x, y), rate));
            uint_value(id)
        }
        B::MoveEmitter => {
            let id = uint(args, 0, name)?;
            let position = (finite(args, 1, "x", name)?, finite(args, 2, "y", name)?);
            let emitter = host.particles_mut().emitters.get_mut(&id).ok_or_else(|| {
                invalid("emitter", format!("unknown emitter `{id}`: create it with `APICA::CreateEmitter`"), name)
            })?;
            emitter.position = position;
            null()
        }
        B::StopEmitter => {
            // Only the owner of an emitter may stop it.
            host.particles_mut().emitters.remove(&uint(args, 0, name)?);
            null()
        }
        _ => unreachable!("routed by the caller"),
    }
}
