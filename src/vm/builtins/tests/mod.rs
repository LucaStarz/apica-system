mod audio;
mod drawing;
mod files;
mod input;
mod maths;
mod methods;
mod settings;

use std::path::PathBuf;
use apica_common::bytecodes::{BuiltinFunctionBytecode, BuiltinMethodBytecode};
use apica_common::operations::repr;
use apica_common::results::{Element, OperationResult};
use apica_common::values::{ListValue, TypeValue, Value};
use crate::host::HeadlessHost;
use crate::vm::builtins::rights::VmRights;
use super::{eval_builtin_function, eval_builtin_method};

fn s(text: &str) -> Element {
    Element::init(Value::string(text))
}

fn u(v: u64) -> Element {
    Element::init(Value::UnsignedInteger(Some(v)))
}

fn error_name(result: OperationResult) -> String {
    match result {
        Err(signal) => match signal.value {
            Value::Error(e) => e.name.unwrap_or_default(),
            other => panic!("expected an error value, got {other:?}"),
        },
        Ok(el) => panic!("expected an error, got {:?}", el.value),
    }
}

/// Unique scratch directory holding the given files.
fn app_dir_with(files: &[(&str, &str)]) -> PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "apica-system-test-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, content) in files {
        std::fs::write(dir.join(name), content).unwrap();
    }
    dir
}

fn int(v: i64) -> Element {
    Element::init(Value::Integer(Some(v)))
}

fn float(v: f64) -> Element {
    Element::init(Value::Float(Some(v)))
}

fn run(host: &mut HeadlessHost, bytecode: BuiltinFunctionBytecode, args: &[Element]) -> Value {
    eval_builtin_function(bytecode, args, VmRights::Mod, host).unwrap().value
}

fn method(host: &mut HeadlessHost, receiver: Value, method: BuiltinMethodBytecode, args: &[Element]) -> OperationResult {
    eval_builtin_method(&Element::init(receiver), method, args, host)
}

fn text_of(result: OperationResult) -> String {
    repr(&result.unwrap())
}

/// A valid WAV file: `samples` silent 16-bit mono samples at 8 kHz.
pub(crate) fn wav_bytes(samples: u32) -> Vec<u8> {
    let data_len = samples * 2;
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&8000u32.to_le_bytes());
    wav.extend_from_slice(&16000u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    wav.resize(wav.len() + data_len as usize, 0);
    wav
}

fn f(v: f64) -> Element {
    Element::init(Value::Float(Some(v)))
}

fn floats(values: &[f64]) -> Element {
    Element::init(Value::List(Box::new(ListValue {
        items: Some(values.iter().map(|&v| Value::Float(Some(v))).collect()),
        r#type: TypeValue::new(apica_common::bytecodes::TypeBytecode::Float, false),
    })))
}

fn call(host: &mut HeadlessHost, bytecode: BuiltinFunctionBytecode, args: &[Element]) -> OperationResult {
    eval_builtin_function(bytecode, args, VmRights::App, host)
}
