//! Finds the start of every function before the top-level code runs, so that global
//! initializers and entrypoints can call functions declared anywhere in the file.
//!
//! The top level is a sequence of declarations: specs, globals, functions and
//! entrypoints. A function is emitted as `Jump <body length>` followed by its body,
//! and functions are numbered in emission order. A `Jump` can also appear inside a
//! global initializer (ternary, `&&`, `||`), so only a `Jump` that starts a
//! declaration is a function.

use crate::vm::program::reader::{BytecodeReader, VmError};
use apica_common::bytecodes::{ApicaBytecode, SpecificationBytecode, TypeBytecode};
use crate::vm::program::specs::AppSpecs;
use apica_common::bytecodes::format::{BYTECODE_VERSION, expand};
use std::collections::HashMap;

pub fn discover_functions(code: &[u8], start_pc: usize) -> HashMap<u16, usize> {
    let mut map = HashMap::new();
    // Malformed bytecode stops the discovery: the functions found so far are kept,
    // and the error surfaces when the top level runs.
    let _ = scan(code, start_pc, &mut map, None);
    map
}

/// Specs of a whole `.apb` file (header included), read without running it.
pub fn read_specs(file: &[u8]) -> Result<AppSpecs, VmError> {
    let code = &*expand(file).ok_or(VmError::DamagedFile)?;
    let mut r = BytecodeReader::new(code, 0);
    let version = r.read_u64()?;
    if version > BYTECODE_VERSION {
        return Err(VmError::UnsupportedVersion(version));
    }
    let mut specs = AppSpecs::default();
    scan(code, r.pc, &mut HashMap::new(), Some(&mut specs))?;
    Ok(specs)
}

/// A minimal `.apb` for tests: the header, the `id` and `version` specs, then `Halt`.
#[cfg(test)]
pub fn apb_with_specs(id: &str, version: &str) -> Vec<u8> {
    apb_with_string_specs(&[(SpecificationBytecode::Id, id), (SpecificationBytecode::Version, version)])
}

/// A minimal `.apb` for tests declaring the given string specs.
#[cfg(test)]
pub fn apb_with_string_specs(specs: &[(SpecificationBytecode, &str)]) -> Vec<u8> {
    let mut code = BYTECODE_VERSION.to_le_bytes().to_vec();
    for &(spec, text) in specs {
        code.push(ApicaBytecode::Specification as u8);
        code.extend_from_slice(&(spec as u16).to_le_bytes());
        code.extend_from_slice(&(text.len() as u32).to_le_bytes());
        code.extend_from_slice(text.as_bytes());
    }
    code.push(ApicaBytecode::Halt as u8);
    code
}

/// Value of the specification `spec`, read into `specs`.
pub fn read_spec_value(spec: SpecificationBytecode, r: &mut BytecodeReader, specs: &mut AppSpecs) -> Result<(), VmError> {
    use SpecificationBytecode as S;
    match spec {
        S::Title => specs.title = r.read_str()?.to_string(),
        S::Id => specs.id = r.read_str()?.to_string(),
        S::Version => specs.version = r.read_str()?.to_string(),
        S::LoggerActivation => specs.logger_enabled = r.read_bool()?,
        S::WindowWidth => specs.window_width = r.read_u64()?,
        S::WindowHeight => specs.window_height = r.read_u64()?,
        S::RendererWidth => specs.renderer_width = r.read_u64()?,
        S::RendererHeight => specs.renderer_height = r.read_u64()?,
        S::Icon => specs.icon = Some(r.read_str()?.to_string()),
    }
    if !specs.declares(spec) {
        specs.declared.push(spec);
    }
    Ok(())
}

fn scan(
    code: &[u8],
    start_pc: usize,
    map: &mut HashMap<u16, usize>,
    mut specs: Option<&mut AppSpecs>,
) -> Result<(), VmError> {
    let mut r = BytecodeReader::new(code, start_pc);
    let mut next_func_idx: u16 = 0;
    // True between two top-level declarations.
    let mut at_declaration_start = true;

    while r.pc < code.len() {
        let op = ApicaBytecode::from_u8(r.read_u8()?)
            .ok_or(VmError::CorruptedBytecode("Unknown ApicaBytecode"))?;

        match op {
            ApicaBytecode::Halt => break,
            ApicaBytecode::Jump if at_declaration_start => {
                let body_len = r.read_u32()? as usize;
                map.insert(next_func_idx, r.pc);
                next_func_idx = next_func_idx.wrapping_add(1);
                r.pc = r.pc.saturating_add(body_len);
            }
            ApicaBytecode::Entrypoint => {
                r.read_u8()?;
                let body_len = r.read_u32()? as usize;
                r.pc = r.pc.saturating_add(body_len);
            }
            ApicaBytecode::Specification if specs.is_some() => {
                let spec = SpecificationBytecode::from_u16(r.read_u16()?)
                    .ok_or(VmError::CorruptedBytecode("Unknown SpecificationBytecode"))?;
                if let Some(specs) = specs.as_deref_mut() {
                    read_spec_value(spec, &mut r, specs)?;
                }
            }
            other => skip_operands(other, &mut r)?,
        }

        at_declaration_start = matches!(
            op,
            ApicaBytecode::Specification
                | ApicaBytecode::TextTable
                | ApicaBytecode::UpdateVariable
                | ApicaBytecode::StorePlace
                | ApicaBytecode::UpdatePlace
                | ApicaBytecode::Entrypoint
                | ApicaBytecode::DeclareVar
                | ApicaBytecode::DeclareConst
                | ApicaBytecode::Pop
        ) || (op == ApicaBytecode::Jump && at_declaration_start);
    }
    Ok(())
}

/// Moves `r` past the operands of `op` (the opcode itself is already read).
fn skip_operands(op: ApicaBytecode, r: &mut BytecodeReader) -> Result<(), VmError> {
    use ApicaBytecode as A;
    match op {
        A::Specification => {
            let spec = SpecificationBytecode::from_u16(r.read_u16()?)
                .ok_or(VmError::CorruptedBytecode("Unknown SpecificationBytecode"))?;
            read_spec_value(spec, r, &mut AppSpecs::default())?;
        }
        A::Entrypoint => {
            r.read_u8()?;
            r.read_u32()?;
        }
        A::LoadConst => match TypeBytecode::from_u8(r.read_u8()?) {
            Some(TypeBytecode::Int | TypeBytecode::UnsignedInt | TypeBytecode::Float) => {
                r.read_u64()?;
            }
            Some(TypeBytecode::Char) => {
                r.read_u32()?;
            }
            Some(TypeBytecode::String) => {
                r.read_str()?;
            }
            _ => return Err(VmError::CorruptedBytecode("Invalid LoadConst type")),
        },
        A::LoadSmall => r.skip(3)?,
        A::TextTable => {
            for _ in 0..r.read_u16()? {
                r.read_str()?;
            }
        }
        A::LoadText => {
            r.read_u16()?;
        }
        A::BuildNamedStruct => {
            r.read_u16()?;
            for _ in 0..r.read_u16()? {
                r.read_u16()?;
            }
        }
        A::Operation => {
            r.read_u8()?;
            r.skip_operands()?;
        }
        A::JumpOnOperation => {
            r.read_u8()?;
            r.read_bool()?;
            r.skip_operands()?;
            r.read_u32()?;
        }
        A::UpdateVariable => {
            r.read_u8()?;
            r.read_bool()?;
            r.read_u16()?;
            r.skip_operands()?;
        }
        A::Compute => {
            r.read_u8()?;
            r.read_u16()?;
            r.skip_operands()?;
        }
        A::StepLoop => {
            r.read_u8()?;
            r.read_u16()?;
            r.read_u8()?;
            r.skip_operands()?;
            r.read_u32()?;
        }
        A::LoadPlace => r.skip_place()?,
        A::StorePlace => {
            r.skip_place()?;
            r.skip_operands()?;
        }
        A::UpdatePlace => {
            r.read_u8()?;
            r.skip_place()?;
            r.skip_operands()?;
        }
        A::BuildType => {
            r.read_type_payload(0)?;
        }
        A::BuildList => {
            r.read_u32()?;
            r.read_type_value(0)?;
        }
        A::BuildDict => {
            r.read_u32()?;
            r.read_type_value(0)?;
            r.read_type_value(0)?;
        }
        A::DeclareVar | A::DeclareConst => {
            r.read_u16()?;
            r.read_bool()?;
        }
        A::LoadVar | A::StoreVar | A::LoadGlobal | A::StoreGlobal => {
            r.read_u16()?;
        }
        A::Call => {
            r.read_u16()?;
            r.read_u8()?;
        }
        A::LoadFunction => {
            r.read_u16()?;
            r.read_type_value(0)?;
        }
        A::Lambda => {
            // The body is code of its own, not top-level declarations.
            r.read_type_value(0)?;
            let body_len = r.read_u32()? as usize;
            r.pc = r.pc.saturating_add(body_len);
        }
        A::CallValue => {
            r.read_u8()?;
            r.read_bool()?;
        }
        A::BuildStruct => {
            r.read_str()?;
            for _ in 0..r.read_u16()? {
                r.read_str()?;
            }
        }
        A::FieldGet | A::FieldRef | A::FieldSet => {
            r.read_u16()?;
        }
        A::BuiltinFunctionCall
        | A::BuiltinFunctionCallSpread
        | A::BuiltinMethodCallOnPlace
        | A::BuiltinMethodCallWithArguments
        | A::BuiltinMethodCallThrough => {
            r.read_u32()?;
            r.read_u8()?;
        }
        A::BuiltinMethodCall => {
            r.read_u32()?;
        }
        A::MemberAccess | A::ConditionalMemberAccess => {
            r.read_str()?;
        }
        A::SwitchTable => {
            r.read_u16()?;
            let kind = apica_common::bytecodes::SwitchKey::from_u8(r.read_u8()?)
                .ok_or(VmError::CorruptedBytecode("Unknown SwitchKey"))?;
            let count = r.read_u16()? as usize;
            r.skip(count * (kind.size() + 4) + 4)?;
        }
        A::BuildIterator | A::Unpack => {
            r.read_u8()?;
        }
        A::NextElement => {
            r.read_u16()?;
            r.read_bool()?;
            r.read_u8()?;
            r.read_u32()?;
        }
        A::ReferenceOf => {
            r.read_bool()?;
            r.read_u16()?;
        }
        A::Jump | A::JumpIfFalse | A::JumpIfTrue | A::JumpIfNotNull | A::LoopBack | A::TryBegin => {
            r.read_u32()?;
        }
        A::Halt
        | A::NoOperation
        | A::EnterScope
        | A::ExitScope
        | A::LoadNull
        | A::LoadTrue
        | A::LoadFalse
        | A::Pop
        | A::Dup
        | A::Assign
        | A::Negate
        | A::Add
        | A::AddAssignment
        | A::LeftIncrement
        | A::RightIncrement
        | A::Subtract
        | A::SubtractAssignment
        | A::LeftDecrement
        | A::RightDecrement
        | A::Multiply
        | A::MultiplyAssignment
        | A::Divide
        | A::DivideAssignment
        | A::Modulo
        | A::ModuloAssignment
        | A::LeftShift
        | A::LeftShiftAssignment
        | A::RightShift
        | A::RightShiftAssignment
        | A::BitwiseAnd
        | A::BitwiseAndAssignment
        | A::BitwiseOr
        | A::BitwiseOrAssignment
        | A::BitwiseXor
        | A::BitwiseXorAssignment
        | A::BitwiseNot
        | A::Equals
        | A::NotEquals
        | A::LessThan
        | A::LessOrEquals
        | A::GreaterThan
        | A::GreaterOrEquals
        | A::LogicalNot
        | A::IndexAccess
        | A::IndexAssign
        | A::Dereference
        | A::ElementRef
        | A::ElementGet
        | A::Cast
        | A::Typeof
        | A::BlankReturn
        | A::FilledReturn
        | A::TryEnd
        | A::Throw
        | A::BuildError => {}
    }
    Ok(())
}
