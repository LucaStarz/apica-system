use apica_common::bytecodes::{ApicaBytecode, OperandKind, TypeBytecode};
use apica_common::bytecodes::format::{MAX_STRING_BYTES, MAX_TYPE_DEPTH};
use apica_common::values::TypeValue;
use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub enum VmError {
    CorruptedBytecode(&'static str),
    UnsupportedVersion(u64),
    /// A compressed file that cannot be read back.
    DamagedFile,
    StackUnderflow,
    StackOverflow,
    UndefinedFunction(u16),
    FuelExhausted,
    Aborted,
    UnhandledException { name: String, details: String, stack_trace: Vec<String> },
}

/// Starts the line of a stack trace that only counts calls.
pub const HIDDEN_CALLS_MARK: char = '…';

/// What stopped the code of an application, and where.
#[derive(Debug, Clone, PartialEq)]
pub struct VmFailure {
    pub error: VmError,
    /// The calls being run, the innermost first. Empty when the bytecode has no debug
    /// information.
    pub stack_trace: Vec<String>,
}

impl From<VmError> for VmFailure {
    fn from(mut error: VmError) -> Self {
        let stack_trace = match &mut error {
            VmError::UnhandledException { stack_trace, .. } => std::mem::take(stack_trace),
            _ => Vec::new(),
        };
        Self { error, stack_trace }
    }
}

impl fmt::Display for VmFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.error {
            VmError::UnhandledException { name, details, .. } => {
                write!(f, "Unhandled exception `{name}`")?;
                if !details.is_empty() {
                    write!(f, ": {details}")?;
                }
            }
            VmError::FuelExhausted => {
                write!(f, "VM fatal error: too many instructions in one frame (an endless loop?)")?;
            }
            VmError::StackOverflow => {
                write!(f, "VM fatal error: stack overflow (an endless recursion?)")?;
            }
            other => write!(f, "VM fatal error: {other:?}")?,
        }
        for call in &self.stack_trace {
            let at = if call.starts_with(HIDDEN_CALLS_MARK) { "" } else { "at " };
            write!(f, "\n    {at}{call}")?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub struct BytecodeReader<'a> {
    pub code: &'a [u8],
    pub pc: usize,
}

impl<'a> BytecodeReader<'a> {
    #[inline(always)]
    pub const fn new(code: &'a [u8], pc: usize) -> Self {
        Self { code, pc }
    }

    #[inline(always)]
    pub const fn remaining(&self) -> usize {
        self.code.len().saturating_sub(self.pc)
    }

    #[inline(always)]
    pub fn read_u8(&mut self) -> Result<u8, VmError> {
        if self.pc >= self.code.len() {
            return Err(VmError::CorruptedBytecode("Unexpected EOF reading u8"));
        }
        let v = self.code[self.pc];
        self.pc += 1;
        Ok(v)
    }

    #[inline(always)]
    pub fn read_bool(&mut self) -> Result<bool, VmError> {
        Ok(self.read_u8()? != 0)
    }

    #[inline(always)]
    pub fn read_u16(&mut self) -> Result<u16, VmError> {
        if self.remaining() < 2 {
            return Err(VmError::CorruptedBytecode("Unexpected EOF reading u16"));
        }
        let bytes = [self.code[self.pc], self.code[self.pc + 1]];
        self.pc += 2;
        Ok(u16::from_le_bytes(bytes))
    }

    #[inline(always)]
    pub fn read_u32(&mut self) -> Result<u32, VmError> {
        if self.remaining() < 4 {
            return Err(VmError::CorruptedBytecode("Unexpected EOF reading u32"));
        }
        let bytes = [
            self.code[self.pc],
            self.code[self.pc + 1],
            self.code[self.pc + 2],
            self.code[self.pc + 3],
        ];
        self.pc += 4;
        Ok(u32::from_le_bytes(bytes))
    }

    #[inline(always)]
    pub fn read_u64(&mut self) -> Result<u64, VmError> {
        if self.remaining() < 8 {
            return Err(VmError::CorruptedBytecode("Unexpected EOF reading u64"));
        }
        let mut bytes = [0u8; 8];
        bytes.copy_from_slice(&self.code[self.pc..self.pc + 8]);
        self.pc += 8;
        Ok(u64::from_le_bytes(bytes))
    }

    #[inline(always)]
    pub fn read_f64(&mut self) -> Result<f64, VmError> {
        Ok(f64::from_bits(self.read_u64()?))
    }

    /// Kinds of the left and right operands of a fused instruction.
    #[inline(always)]
    pub fn read_operand_kinds(&mut self) -> Result<(OperandKind, OperandKind), VmError> {
        let raw = self.read_u8()?;
        match (OperandKind::from_u8(raw & 0x0F), OperandKind::from_u8(raw >> 4)) {
            (Some(left), Some(right)) => Ok((left, right)),
            _ => Err(VmError::CorruptedBytecode("Unknown OperandKind")),
        }
    }

    /// Bytes of the operand `kind` written at `at`.
    #[inline(always)]
    pub fn operand_size(&self, kind: OperandKind, at: usize) -> Result<usize, VmError> {
        match kind {
            OperandKind::Place => {
                let length = self.code.get(at).ok_or(VmError::CorruptedBytecode("Unexpected EOF reading a place"))?;
                Ok(1 + *length as usize)
            }
            kind => Ok(kind.size()),
        }
    }

    /// Moves past a place.
    pub fn skip_place(&mut self) -> Result<(), VmError> {
        self.skip(self.operand_size(OperandKind::Place, self.pc)?)
    }

    /// Moves past `bytes` bytes.
    pub fn skip(&mut self, bytes: usize) -> Result<(), VmError> {
        if bytes > self.remaining() {
            return Err(VmError::CorruptedBytecode("Unexpected EOF"));
        }
        self.pc += bytes;
        Ok(())
    }

    /// Moves past the operands of a fused instruction, kinds included.
    pub fn skip_operands(&mut self) -> Result<(), VmError> {
        let (left, right) = self.read_operand_kinds()?;
        self.skip(self.operand_size(left, self.pc)?)?;
        self.skip(self.operand_size(right, self.pc)?)
    }

    pub fn read_str(&mut self) -> Result<&'a str, VmError> {
        let len = self.read_u32()? as usize;
        if len > MAX_STRING_BYTES || len > self.remaining() {
            return Err(VmError::CorruptedBytecode("String length out of bounds"));
        }
        let slice = &self.code[self.pc..self.pc + len];
        self.pc += len;
        core::str::from_utf8(slice).map_err(|_| VmError::CorruptedBytecode("Invalid UTF-8 string"))
    }

    pub fn read_type_value(&mut self, depth: usize) -> Result<TypeValue, VmError> {
        if depth > MAX_TYPE_DEPTH {
            return Err(VmError::CorruptedBytecode("Type nesting depth exceeded"));
        }
        let op = self.read_u8()?;
        if ApicaBytecode::from_u8(op) != Some(ApicaBytecode::BuildType) {
            return Err(VmError::CorruptedBytecode("Expected BuildType opcode"));
        }
        self.read_type_payload(depth)
    }

    pub fn read_type_payload(&mut self, depth: usize) -> Result<TypeValue, VmError> {
        if depth > MAX_TYPE_DEPTH {
            return Err(VmError::CorruptedBytecode("Type nesting depth exceeded"));
        }
        let kind_raw = self.read_u8()?;
        let kind = TypeBytecode::from_u8(kind_raw)
            .ok_or(VmError::CorruptedBytecode("Unknown TypeBytecode"))?;
        let is_nullable = self.read_bool()?;
        let child_count = self.read_u8()? as usize;

        let mut contained = Vec::with_capacity(child_count.min(8));
        for _ in 0..child_count {
            contained.push(self.read_type_value(depth + 1)?);
        }

        if kind == TypeBytecode::Struct {
            // `struct<Name>`: the name of the structure follows.
            let name = self.read_str()?;
            return Ok(TypeValue::structure(name, is_nullable));
        }
        Ok(TypeValue::with_contained(kind, is_nullable, contained))
    }
}