use apica_common::elements::element::Element;
use apica_common::elements::modifier::ElementModifier;
use apica_common::values::stack_trace::ValueStackTrace;
use apica_common::values::value::Value;

// BytecodeReader errors
pub const RDR_ERROR_INCORRECT_APB_FILE: &str = "Failed to find or open APB file";
pub const RDR_ERROR_UNKNOWN_BYTECODE: &str = "An unknown Apica Bytecode was found";
pub const RDR_ERROR_UNKNOWN_TYPE_BYTECODE: &str = "An unknown Apica Type Bytecode was found";
pub const RDR_ERROR_READ_U8: &str = "Failed to read a 8-bit word";
pub const RDR_ERROR_READ_U16: &str = "Failed to read a 16-bit word";
pub const RDR_ERROR_READ_U32: &str = "Failed to read a 32-bit word";
pub const RDR_ERROR_READ_U64: &str = "Failed to read a 64-bit word";
pub const RDR_ERROR_READ_F32: &str = "Failed to read a 32-bit floating-word";
pub const RDR_ERROR_READ_F64: &str = "Failed to read a 64-bit floating-word";
pub const RDR_ERROR_READ_STRING: &str = "Failed to read a string";
pub const RDR_ERROR_READ_BYTECODE: &str = "Failed to read an Apica Bytecode";
pub const RDR_ERROR_READ_ENTRYPOINT_BYTECODE: &str = "Failed to read an Apica Entrypoint Bytecode";
pub const RDR_ERROR_READ_SPECIFICATION_BYTECODE: &str = "Failed to read an Apica Specification Bytecode";
pub const RDR_ERROR_READ_BUILTIN_FUNCTION_BYTECODE: &str = "Failed to read an Apica Builtin-Function Bytecode";
pub const RDR_ERROR_READ_TYPE_BYTECODE: &str = "Failed to read an Apica Type Bytecode";

// Evaluator errors
pub const EVL_ERROR_GET_ENTRYPOINT: &str = "Failed to access to an entrypoint and evaluate it";
pub const EVL_ERROR_CORRUPTED_BREAK: &str = "An incorrect use of break-statement outside a loop was found";
pub const EVL_ERROR_CORRUPTED_CONTINUE: &str = "An incorrect use of continue-statement outside a loop was found";
pub const EVL_ERROR_CORRUPTED_RETURN: &str = "An incorrect use of return-statement outside a function was found";
pub const EVL_ERROR_TOO_BIG_ID: &str = "A too big element id was passed to the EvaluatorSystem";
pub const EVL_ERROR_UNKNOWN_BUILTIN_FUNCTION: &str = "An unknown built-in function call was found";
pub const EVL_ERROR_UNKNOWN_BINARY_OPERATOR: &str = "An unknown binary operator bytecode was found";
pub const EVL_ERROR_UNKNOWN_UNARY_OPERATOR: &str = "An unknown unary operator bytecode was found";

// Error names
pub const ARGUMENT_ERROR: &str = "ArgumentsError";
pub const PATH_ERROR: &str = "PathError";
pub const DATE_TIME_ERROR: &str = "DateTimeError";

pub fn too_few_arguments(expected: usize, passed: usize) -> Element {
    Element::new(
        ElementModifier::ERROR,
        Value::StackTrace(Box::new(ValueStackTrace::with_details(
            ARGUMENT_ERROR.into(),
            format!("Too few arguments. Expected {}, got {}.", expected, passed),
        )))
    )
}

pub fn too_many_arguments(expected: usize, passed: usize) -> Element {
    Element::new(
        ElementModifier::ERROR,
        Value::StackTrace(Box::new(ValueStackTrace::with_details(
            ARGUMENT_ERROR.into(),
            format!("Too many arguments. Expected {}, got {}", expected, passed)
        )))
    )
}

pub fn too_few_rights() -> Element {
    Element::new(
        ElementModifier::ERROR,
        Value::StackTrace(Box::new(ValueStackTrace::with_details(
            String::from("RightsError"),
            String::from("Too many rights to call this builtin-function")
        )))
    )
}

pub fn access_error() -> Element {
    Element::new(
        ElementModifier::ERROR,
        Value::StackTrace(Box::new(ValueStackTrace::with_details(
            String::from("AccessError"),
            String::from("A call to an undefined variable or constant was found")
        )))
    )
}