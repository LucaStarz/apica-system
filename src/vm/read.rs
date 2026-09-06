use std::io::Read;
use apica_common::bytecodes::apica::ApicaBytecode;
use apica_common::bytecodes::builtin_function::ApicaBuiltinFunctionBytecode;
use apica_common::bytecodes::entrypoint::ApicaEntrypointBytecode;
use apica_common::bytecodes::specification::ApicaSpecificationBytecode;
use apica_common::bytecodes::types::ApicaTypeBytecode;
use winit::event_loop::EventLoopProxy;
use crate::utils::commands::VMToSystemCommand;
use crate::utils::{constants, errors};

pub fn read_u8(file: &mut std::fs::File, sender: &EventLoopProxy<VMToSystemCommand>) -> Option<u8> {
    let mut byte = [0u8; 1];
    match file.read_exact(&mut byte) {
        Ok(_) => Some(byte[0]),
        Err(_) => {
            sender.send_event(VMToSystemCommand::Log(
                errors::RDR_ERROR_READ_U8.into(),
                constants::COLOR_ERROR
            )).unwrap_or(());
            None
        }
    }
}

#[allow(dead_code)]
pub fn read_u16(file: &mut std::fs::File, sender: &EventLoopProxy<VMToSystemCommand>) -> Option<u16> {
    let mut buffer = [0u8; 2];
    match file.read_exact(&mut buffer) {
        Ok(_) => Some(u16::from_le_bytes(buffer)),
        Err(_) => {
            sender.send_event(VMToSystemCommand::Log(
                errors::RDR_ERROR_READ_U16.into(),
                constants::COLOR_ERROR
            )).unwrap_or(());
            None
        }
    }
}

pub fn read_u32(file: &mut std::fs::File, sender: &EventLoopProxy<VMToSystemCommand>) -> Option<u32> {
    let mut buffer = [0u8; 4];
    match file.read_exact(&mut buffer) { 
        Ok(_) => Some(u32::from_le_bytes(buffer)),
        Err(_) => {
            sender.send_event(VMToSystemCommand::Log(
                errors::RDR_ERROR_READ_U32.into(),
                constants::COLOR_ERROR
            )).unwrap_or(());
            None
        }
    }
}

pub fn read_u64(file: &mut std::fs::File, sender: &EventLoopProxy<VMToSystemCommand>) -> Option<u64> {
    let mut buffer = [0u8; 8];
    match file.read_exact(&mut buffer) { 
        Ok(_) => Some(u64::from_le_bytes(buffer)),
        Err(_) => {
            sender.send_event(VMToSystemCommand::Log(
                errors::RDR_ERROR_READ_U64.into(),
                constants::COLOR_ERROR
            )).unwrap_or(());
            None
        }
    }
}

pub fn read_f32(file: &mut std::fs::File, sender: &EventLoopProxy<VMToSystemCommand>) -> Option<f32> {
    let mut buffer = [0u8; 4];
    match file.read_exact(&mut buffer) {
        Ok(_) => Some(f32::from_le_bytes(buffer)),
        Err(_) => {
            sender.send_event(VMToSystemCommand::Log(
                errors::RDR_ERROR_READ_F32.into(),
                constants::COLOR_ERROR
            )).unwrap_or(());
            None
        }
    }
}

pub fn read_f64(file: &mut std::fs::File, sender: &EventLoopProxy<VMToSystemCommand>) -> Option<f64> {
    let mut buffer = [0u8; 8];
    match file.read_exact(&mut buffer) {
        Ok(_) => Some(f64::from_le_bytes(buffer)),
        Err(_) => {
            sender.send_event(VMToSystemCommand::Log(
                errors::RDR_ERROR_READ_F64.into(),
                constants::COLOR_ERROR
            )).unwrap_or(());
            None
        }
    }
}

pub fn read_string(file: &mut std::fs::File, sender: &EventLoopProxy<VMToSystemCommand>) -> Option<String> {
    let mut string = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        match file.read_exact(&mut byte) {
            Ok(_) => {
                if byte[0] == b'\0' {
                    return Some(String::from_utf8_lossy(&string).to_string());
                }

                string.push(byte[0]);
            },
            Err(_) => {
                sender.send_event(VMToSystemCommand::Log(
                    errors::RDR_ERROR_READ_STRING.into(),
                    constants::COLOR_ERROR
                )).unwrap_or(());
                return None;
            }
        }
    }
}

pub fn read_bytecode(file: &mut std::fs::File, sender: &EventLoopProxy<VMToSystemCommand>) -> Option<ApicaBytecode> {
    let mut buf = [0u8; 4];
    if let Ok(_) = file.read_exact(&mut buf) && let Ok(bytecode) = ApicaBytecode::try_from(u32::from_le_bytes(buf)) {
        Some(bytecode)
    } else {
        sender.send_event(VMToSystemCommand::Log(
            errors::RDR_ERROR_READ_BYTECODE.into(),
            constants::COLOR_ERROR
        )).unwrap_or(());
        None
    }
}

pub fn read_entrypoint_bytecode(file: &mut std::fs::File, sender: &EventLoopProxy<VMToSystemCommand>) -> Option<ApicaEntrypointBytecode> {
    let mut buffer = [0u8; 1];
    if let Ok(_) = file.read_exact(&mut buffer) && let Ok(bytecode) = ApicaEntrypointBytecode::try_from(u8::from_le_bytes(buffer)) {
        Some(bytecode)
    } else {
        sender.send_event(VMToSystemCommand::Log(
            errors::RDR_ERROR_READ_ENTRYPOINT_BYTECODE.into(),
            constants::COLOR_ERROR
        )).unwrap_or(());
        None
    }
}

pub fn read_specification_bytecode(file: &mut std::fs::File, sender: &EventLoopProxy<VMToSystemCommand>) -> Option<ApicaSpecificationBytecode> {
    let mut buffer = [0u8; 2];
    if let Ok(_) = file.read_exact(&mut buffer) && let Ok(bytecode) = ApicaSpecificationBytecode::try_from(u16::from_le_bytes(buffer))  {
        Some(bytecode)
    } else {
        sender.send_event(VMToSystemCommand::Log(
            errors::RDR_ERROR_READ_SPECIFICATION_BYTECODE.into(),
            constants::COLOR_ERROR
        )).unwrap_or(());
        None
    }
}

pub fn read_builtin_function_bytecode(file: &mut std::fs::File, sender: &EventLoopProxy<VMToSystemCommand>) -> Option<ApicaBuiltinFunctionBytecode> {
    let mut buffer = [0u8; 4];
    if let Ok(_) = file.read_exact(&mut buffer) && let Ok(bytecode) = ApicaBuiltinFunctionBytecode::try_from(u32::from_le_bytes(buffer)) {
        Some(bytecode)
    } else {
        sender.send_event(VMToSystemCommand::Log(
            errors::RDR_ERROR_READ_BUILTIN_FUNCTION_BYTECODE.into(),
            constants::COLOR_ERROR
        )).unwrap_or(());
        None
    }
}

pub fn read_type_bytecode(file: &mut std::fs::File, sender: &EventLoopProxy<VMToSystemCommand>) -> Option<ApicaTypeBytecode> {
    let mut buffer = [0u8; 1];
    if let Ok(_) = file.read_exact(&mut buffer) && let Ok(bytecode) = ApicaTypeBytecode::try_from(u8::from_le_bytes(buffer)) {
        Some(bytecode)
    } else {
        sender.send_event(VMToSystemCommand::Log(
            errors::RDR_ERROR_READ_TYPE_BYTECODE.into(),
            constants::COLOR_ERROR
        )).unwrap_or(());
        None
    }
}