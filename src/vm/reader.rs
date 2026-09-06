use crate::utils::commands::VMToSystemCommand;
use crate::utils::{constants, errors};
use crate::vm::nodes::builtin_func_call::NodeBuiltinFunctionCall;
use crate::vm::nodes::compound::NodeCompound;
use crate::vm::nodes::const_decl::NodeConstantDeclaration;
use crate::vm::nodes::control_flow::blank_return::NodeBlankReturn;
use crate::vm::nodes::control_flow::break_::NodeBreak;
use crate::vm::nodes::control_flow::continue_::NodeContinue;
use crate::vm::nodes::control_flow::for_::NodeFor;
use crate::vm::nodes::control_flow::if_::NodeIf;
use crate::vm::nodes::control_flow::if_else::NodeIfElse;
use crate::vm::nodes::control_flow::while_::NodeWhile;
use crate::vm::nodes::literal::NodeLiteral;
use crate::vm::nodes::no_op::NodeNoOperation;
use crate::vm::nodes::node::Node;
#[cfg(debug_assertions)]
use crate::vm::nodes::node::NodeTrait;
use crate::vm::nodes::operations::add::NodeAddition;
use crate::vm::nodes::operations::assign::NodeAssignation;
use crate::vm::nodes::operations::bitwise_not::NodeBitwiseNot;
use crate::vm::nodes::operations::convert::NodeConversion;
use crate::vm::nodes::operations::decrement::NodeDecrement;
use crate::vm::nodes::operations::decrement_left::NodeLeftDecrement;
use crate::vm::nodes::operations::greater::NodeGreaterThan;
use crate::vm::nodes::operations::greater_equals::NodeGreaterEquals;
use crate::vm::nodes::operations::increment::NodeIncrement;
use crate::vm::nodes::operations::increment_left::NodeLeftIncrement;
use crate::vm::nodes::operations::less::NodeLessThan;
use crate::vm::nodes::operations::less_equals::NodeLessEquals;
use crate::vm::nodes::operations::multiply::NodeMultiply;
use crate::vm::nodes::operations::subtract::NodeSubtraction;
use crate::vm::nodes::operations::unary_not::NodeUnaryNot;
use crate::vm::nodes::ternary_op::NodeTernaryOperation;
use crate::vm::nodes::var_const_call::NodeVarConstCall;
use crate::vm::nodes::var_decl::NodeVariableDeclaration;
use crate::vm::read;
use apica_common::bytecodes::apica::ApicaBytecode;
use apica_common::bytecodes::entrypoint::ApicaEntrypointBytecode;
use apica_common::bytecodes::specification::ApicaSpecificationBytecode;
use apica_common::bytecodes::types::ApicaTypeBytecode;
use apica_common::values::bool::ValueBool;
use apica_common::values::f32::ValueF32;
use apica_common::values::f64::ValueF64;
use apica_common::values::null::ValueNull;
use apica_common::values::string::ValueString;
use apica_common::values::u32::ValueU32;
use apica_common::values::u64::ValueU64;
use apica_common::values::value::Value;
use std::collections::HashMap;
use winit::event_loop::EventLoopProxy;
use crate::vm::nodes::control_flow::filled_return::NodeFilledReturn;
use crate::vm::nodes::operations::bitwise_and::NodeBitwiseAnd;
use crate::vm::nodes::operations::bitwise_or::NodeBitwiseOr;
use crate::vm::nodes::operations::bitwise_xor::NodeBitwiseXor;
use crate::vm::nodes::operations::equals::NodeEquals;
use crate::vm::nodes::operations::not_equals::NodeNotEquals;

pub struct BytecodeReader {
    specifications: HashMap<ApicaSpecificationBytecode, Value>,
    entry_nodes: HashMap<ApicaEntrypointBytecode, Node>,
}

impl BytecodeReader {
    pub fn new() -> BytecodeReader {
        BytecodeReader { specifications: HashMap::new(), entry_nodes: HashMap::new() }
    }

    fn clear(&mut self) {
        self.specifications.clear();
        self.entry_nodes.clear();
    }

    pub fn specification(&self, bytecode: &ApicaSpecificationBytecode) -> Option<&Value> {
        self.specifications.get(bytecode)
    }

    pub fn entry_node(&self, bytecode: &ApicaEntrypointBytecode) -> Option<&Node> {
        self.entry_nodes.get(bytecode)
    }

    pub fn read_app(&mut self, app_name: &str, sender: &EventLoopProxy<VMToSystemCommand>) -> bool {
        self.clear();
        let filepath = format!("{}/{}/{}.apb", constants::APPLICATION_DIR, app_name, app_name);
        if let Ok(mut input_file) = std::fs::File::open(&filepath) {
            // Read specifications
            loop {
                let spec_bytecode = match read::read_specification_bytecode(&mut input_file, sender) {
                    Some(spec_bytecode) => spec_bytecode,
                    None => return false,
                };

                if spec_bytecode == ApicaSpecificationBytecode::EndOfSpecification { break; }
                if !self.read_specification(&mut input_file, sender, spec_bytecode) { return false; }
            }

            // Read nodes
            loop {
                let bytecode = match read::read_bytecode(&mut input_file, sender) {
                    Some(bytecode) => bytecode,
                    None => return false,
                };

                if bytecode != ApicaBytecode::Entrypoint { break; }
                if !self.read_entrypoint(&mut input_file, sender) { return false; }
            }

            true
        } else {
            sender.send_event(VMToSystemCommand::Log(
                format!("{}: `{}`", errors::RDR_ERROR_INCORRECT_APB_FILE, filepath),
                constants::COLOR_ERROR
            )).unwrap_or(());
            false
        }
    }

    fn read_specification(&mut self, file: &mut std::fs::File, sender: &EventLoopProxy<VMToSystemCommand>, bytecode: ApicaSpecificationBytecode) -> bool {
        match bytecode {
            ApicaSpecificationBytecode::Title => self.read_specification_string(file, sender, bytecode),
            ApicaSpecificationBytecode::Id => self.read_specification_string(file, sender, bytecode),
            ApicaSpecificationBytecode::Version => self.read_specification_string(file, sender, bytecode),

            ApicaSpecificationBytecode::LoggerActivation => self.read_specification_bool(file, sender, bytecode),

            ApicaSpecificationBytecode::WindowWidth => self.read_specification_u32(file, sender, bytecode),
            ApicaSpecificationBytecode::WindowHeight => self.read_specification_u32(file, sender, bytecode),

            ApicaSpecificationBytecode::IdCount => self.read_specification_u32(file, sender, bytecode),

            ApicaSpecificationBytecode::EndOfSpecification => true,
        }
    }

    fn read_entrypoint(&mut self, file: &mut std::fs::File, sender: &EventLoopProxy<VMToSystemCommand>) -> bool {
        let entry_bytecode = match read::read_entrypoint_bytecode(file, sender) {
            Some(entry_bytecode) => entry_bytecode,
            None => return false,
        };

        let bytecode = match read::read_bytecode(file, sender) {
            Some(bytecode) => bytecode,
            None => return false,
        };

        let body = match self.read_node(file, sender, bytecode) {
            Some(body) => body,
            None => return false,
        };

        #[cfg(debug_assertions)]
        body.show(&mut String::new());

        self.entry_nodes.insert(entry_bytecode, body);
        sender.send_event(VMToSystemCommand::Log(
            format!("Entrypoint read successfully: {:?}\n", entry_bytecode),
            constants::COLOR_SUCCESS
        )).unwrap_or(());
        true
    }

    fn read_node(&self, file: &mut std::fs::File, sender: &EventLoopProxy<VMToSystemCommand>, bytecode: ApicaBytecode) -> Option<Node> {
        match bytecode {
            ApicaBytecode::Add | ApicaBytecode::Subtract | ApicaBytecode::Multiply |
            ApicaBytecode::BitwiseOr | ApicaBytecode::BitwiseXor | ApicaBytecode::BitwiseAnd |
            ApicaBytecode::LessThan | ApicaBytecode::LessOrEquals | ApicaBytecode::GreaterThan  | ApicaBytecode::GreaterOrEquals |
            ApicaBytecode::Equals | ApicaBytecode::NotEquals | ApicaBytecode::As
                => self.read_node_binary_op(file, sender, bytecode),

            ApicaBytecode::Not | ApicaBytecode::BitwiseNot 
                => self.read_node_unary_op(file, sender, bytecode),

            ApicaBytecode::Increment | ApicaBytecode::LeftIncrement | ApicaBytecode::Decrement | ApicaBytecode::LeftDecrement
                => self.read_node_unary_op_id(file, sender, bytecode),

            ApicaBytecode::Assign
                => self.read_node_binary_op_id(file, sender, bytecode),

            ApicaBytecode::BlankReturn => Some(Node::BlankReturn(NodeBlankReturn::new())),
            ApicaBytecode::Break => Some(Node::Break(NodeBreak::new())),
            ApicaBytecode::BuiltinFuncCall => self.read_node_builtin_func_call(file, sender),
            ApicaBytecode::Compound => self.read_node_compound(file, sender),
            ApicaBytecode::ConstDecl => self.read_node_var_const_decl(file, sender, true),
            ApicaBytecode::Continue => Some(Node::Continue(NodeContinue::new())),
            ApicaBytecode::FilledReturn => self.read_node_filled_return(file, sender),
            ApicaBytecode::For => self.read_node_for(file, sender),
            ApicaBytecode::If => self.read_node_if(file, sender, false),
            ApicaBytecode::IfElse => self.read_node_if(file, sender, true),
            ApicaBytecode::Literal => self.read_node_literal(file, sender),
            ApicaBytecode::NoOperation => Some(Node::NoOp(NodeNoOperation::new())),
            ApicaBytecode::QuestionOperation => self.read_node_ternary_op(file, sender),
            ApicaBytecode::VarConstCall => self.read_node_var_const_call(file, sender),
            ApicaBytecode::VarDecl => self.read_node_var_const_decl(file, sender, false),
            ApicaBytecode::While => self.read_node_while(file, sender),

            _ => {
                sender.send_event(VMToSystemCommand::Log(
                    format!("{}: `{:?}`", errors::RDR_ERROR_UNKNOWN_BYTECODE, bytecode),
                    constants::COLOR_ERROR
                )).unwrap_or(());
                None
            }
        }
    }

    fn read_node_binary_op(&self, file: &mut std::fs::File, sender: &EventLoopProxy<VMToSystemCommand>, op_bytecode: ApicaBytecode) -> Option<Node> {
        let left_bytecode = match read::read_bytecode(file, sender) {
            Some(left_bytecode) => left_bytecode,
            None => return None,
        };

        let left_operand = match self.read_node(file, sender, left_bytecode) {
            Some(left_operand) => left_operand,
            None => return None,
        };

        let right_bytecode = match read::read_bytecode(file, sender) {
            Some(right_bytecode) => right_bytecode,
            None => return None,
        };

        let right_operand = match self.read_node(file, sender, right_bytecode) {
            Some(right_operand) => right_operand,
            None => return None,
        };

        match op_bytecode {
            ApicaBytecode::Add => Some(Node::Add(NodeAddition::new(Box::new(left_operand), Box::new(right_operand)))),
            ApicaBytecode::Subtract => Some(Node::Subtract(NodeSubtraction::new(Box::new(left_operand), Box::new(right_operand)))),
            ApicaBytecode::Multiply => Some(Node::Multiply(NodeMultiply::new(Box::new(left_operand), Box::new(right_operand)))),

            ApicaBytecode::BitwiseOr => Some(Node::BitwiseOr(NodeBitwiseOr::new(Box::new(left_operand), Box::new(right_operand)))),
            ApicaBytecode::BitwiseXor => Some(Node::BitwiseXor(NodeBitwiseXor::new(Box::new(left_operand), Box::new(right_operand)))),
            ApicaBytecode::BitwiseAnd => Some(Node::BitwiseAnd(NodeBitwiseAnd::new(Box::new(left_operand), Box::new(right_operand)))),
            
            ApicaBytecode::LessThan => Some(Node::LessThan(NodeLessThan::new(Box::new(left_operand), Box::new(right_operand)))),
            ApicaBytecode::LessOrEquals => Some(Node::LessEquals(NodeLessEquals::new(Box::new(left_operand), Box::new(right_operand)))),
            ApicaBytecode::GreaterThan => Some(Node::GreaterThan(NodeGreaterThan::new(Box::new(left_operand), Box::new(right_operand)))),
            ApicaBytecode::GreaterOrEquals => Some(Node::GreaterEquals(NodeGreaterEquals::new(Box::new(left_operand), Box::new(right_operand)))),

            ApicaBytecode::Equals => Some(Node::Equals(NodeEquals::new(Box::new(left_operand), Box::new(right_operand)))),
            ApicaBytecode::NotEquals => Some(Node::NotEquals(NodeNotEquals::new(Box::new(left_operand), Box::new(right_operand)))),
            ApicaBytecode::As => Some(Node::Convert(NodeConversion::new(Box::new(left_operand), Box::new(right_operand)))),

            _ => {
                sender.send_event(VMToSystemCommand::Log(
                    format!("{}: `{:?}`", errors::EVL_ERROR_UNKNOWN_BINARY_OPERATOR, op_bytecode),
                    constants::COLOR_ERROR
                )).unwrap_or(());
                None
            },
        }
    }

    fn read_node_binary_op_id(&self, file: &mut std::fs::File, sender: &EventLoopProxy<VMToSystemCommand>, op_bytecode: ApicaBytecode) -> Option<Node> {
        let left = match read::read_u32(file, sender) {
            Some(left) => left,
            None => return None,
        };

        let right_bytecode = match read::read_bytecode(file, sender) {
            Some(right_bytecode) => right_bytecode,
            None => return None,
        };

        let right = match self.read_node(file, sender, right_bytecode) {
            Some(right) => right,
            None => return None,
        };

        match op_bytecode {
            ApicaBytecode::Assign => Some(Node::Assign(NodeAssignation::new(left, Box::new(right)))),

            _ => {
                sender.send_event(VMToSystemCommand::Log(
                    format!("{}: `{:?}`", errors::EVL_ERROR_UNKNOWN_BINARY_OPERATOR, op_bytecode),
                    constants::COLOR_ERROR
                )).unwrap_or(());
                None
            },
        }
    }

    fn read_node_builtin_func_call(&self, file: &mut std::fs::File, sender: &EventLoopProxy<VMToSystemCommand>) -> Option<Node> {
        let func_bytecode = match read::read_builtin_function_bytecode(file, sender) {
            Some(func_bytecode) => func_bytecode,
            None => return None,
        };

        let parameters_size = match read::read_u32(file, sender) {
            Some(parameters_size) => parameters_size,
            None => return None,
        };

        let mut parameters = Vec::with_capacity(parameters_size as usize);
        loop {
            let bytecode = match read::read_bytecode(file, sender) {
                Some(bytecode) => bytecode,
                None => return None,
            };

            if bytecode == ApicaBytecode::EndOfBlock { break; }

            let param = match self.read_node(file, sender, bytecode) {
                Some(param) => param,
                None => return None,
            };

            parameters.push(param);
        }

        Some(Node::BuiltinFunctionCall(NodeBuiltinFunctionCall::new(func_bytecode, parameters)))
    }

    fn read_node_compound(&self, file: &mut std::fs::File, sender: &EventLoopProxy<VMToSystemCommand>) -> Option<Node> {
        let size = match read::read_u32(file, sender) {
            Some(size) => size,
            None => return None,
        };

        let mut nodes = Vec::with_capacity(size as usize);
        loop {
            let bytecode = match read::read_bytecode(file, sender) {
                Some(bytecode) => bytecode,
                None => return None,
            };

            if bytecode == ApicaBytecode::EndOfBlock { break; }

            let node = match self.read_node(file, sender, bytecode) {
                Some(node) => node,
                None => return None,
            };

            nodes.push(node);
        }

        Some(Node::Compound(NodeCompound::new(nodes)))
    }

    fn read_node_if(&self, file: &mut std::fs::File, sender: &EventLoopProxy<VMToSystemCommand>, has_else: bool) -> Option<Node> {
        let condition_bytecode = match read::read_bytecode(file, sender) {
            Some(condition_bytecode) => condition_bytecode,
            None => return None,
        };

        let condition = match self.read_node(file, sender, condition_bytecode) {
            Some(condition) => condition,
            None => return None,
        };

        let if_body_bytecode = match read::read_bytecode(file, sender) {
            Some(if_body_bytecode) => if_body_bytecode,
            None => return None,
        };

        let if_body = match self.read_node(file, sender, if_body_bytecode) {
            Some(if_body) => if_body,
            None => return None,
        };

        if has_else {
            let else_body_bytecode = match read::read_bytecode(file, sender) {
                Some(else_body_bytecode) => else_body_bytecode,
                None => return None,
            };

            let else_body = match self.read_node(file, sender, else_body_bytecode) {
                Some(else_body) => else_body,
                None => return None,
            };

            Some(Node::IfElse(NodeIfElse::new(Box::new(condition), Box::new(if_body), Box::new(else_body))))
        } else {
            Some(Node::If(NodeIf::new(Box::new(condition), Box::new(if_body))))
        }
    }

    fn read_node_literal(&self, file: &mut std::fs::File, sender: &EventLoopProxy<VMToSystemCommand>) -> Option<Node> {
        let type_bytecode = match read::read_type_bytecode(file, sender) {
            Some(type_bytecode) => type_bytecode,
            None => return None,
        };

        match type_bytecode {
            ApicaTypeBytecode::Null => Some(Node::Literal(NodeLiteral::new(
                Value::Null(ValueNull::new())
            ))),

            ApicaTypeBytecode::U32 => match read::read_u32(file, sender) {
                Some(value) => Some(Node::Literal(NodeLiteral::new(
                    Value::U32(ValueU32::with_value(value)),
                ))),
                None => None,
            },

            ApicaTypeBytecode::U64 => match read::read_u64(file, sender) {
                Some(value) => Some(Node::Literal(NodeLiteral::new(
                    Value::U64(ValueU64::with_value(value)),
                ))),
                None => None,
            },
            
            ApicaTypeBytecode::F32 => match read::read_f32(file, sender) { 
                Some(value) => Some(Node::Literal(NodeLiteral::new(
                    Value::F32(ValueF32::with_value(value)),
                ))),
                None => None,
            },
            
            ApicaTypeBytecode::F64 => match read::read_f64(file, sender) { 
                Some(value) => Some(Node::Literal(NodeLiteral::new(
                    Value::F64(ValueF64::with_value(value)),
                ))),
                None => None,
            },

            ApicaTypeBytecode::Bool => match read::read_u8(file, sender) {
                Some(value) => Some(Node::Literal(NodeLiteral::new(
                    Value::Bool(ValueBool::with_value(value != 0))
                ))),
                None => None,
            },

            ApicaTypeBytecode::String => match read::read_string(file, sender) {
                Some(value) => Some(Node::Literal(NodeLiteral::new(
                    Value::String(ValueString::with_value(value)),
                ))),
                None => None,
            },

            _ => {
                sender.send_event(VMToSystemCommand::Log(
                    format!("{}: `{:?}`", errors::RDR_ERROR_UNKNOWN_TYPE_BYTECODE, type_bytecode),
                    constants::COLOR_ERROR
                )).unwrap_or(());
                None
            },
        }
    }

    fn read_node_ternary_op(&self, file: &mut std::fs::File, sender: &EventLoopProxy<VMToSystemCommand>) -> Option<Node> {
        let condition_bytecode = match read::read_bytecode(file, sender) {
            Some(condition_bytecode) => condition_bytecode,
            None => return None,
        };

        let condition = match self.read_node(file, sender, condition_bytecode) {
            Some(condition) => condition,
            None => return None,
        };

        let true_expression_bytecode = match read::read_bytecode(file, sender) {
            Some(true_expression_bytecode) => true_expression_bytecode,
            None => return None,
        };

        let true_expression = match self.read_node(file, sender, true_expression_bytecode) {
            Some(true_expression) => true_expression,
            None => return None,
        };

        let false_expression_bytecode = match read::read_bytecode(file, sender) {
            Some(false_expression_bytecode) => false_expression_bytecode,
            None => return None,
        };

        let false_expression = match self.read_node(file, sender, false_expression_bytecode) {
            Some(false_expression) => false_expression,
            None => return None,
        };

        Some(Node::TernaryOp(NodeTernaryOperation::new(Box::new(condition), Box::new(true_expression), Box::new(false_expression))))
    }

    fn read_node_unary_op(&self, file: &mut std::fs::File, sender: &EventLoopProxy<VMToSystemCommand>, op_bytecode: ApicaBytecode) -> Option<Node> {
        let operand_bytecode = match read::read_bytecode(file, sender) {
            Some(operand_bytecode) => operand_bytecode,
            None => return None,
        };

        let operand = match self.read_node(file, sender, operand_bytecode) {
            Some(operand) => operand,
            None => return None,
        };

        match op_bytecode {
            ApicaBytecode::Not => Some(Node::UnaryNot(NodeUnaryNot::new(Box::new(operand)))),
            ApicaBytecode::BitwiseNot => Some(Node::BitwiseNot(NodeBitwiseNot::new(Box::new(operand)))),

            _ => {
                sender.send_event(VMToSystemCommand::Log(
                    format!("{}: `{:?}`", errors::EVL_ERROR_UNKNOWN_UNARY_OPERATOR, op_bytecode),
                    constants::COLOR_ERROR
                )).unwrap_or(());
                None
            }
        }
    }

    fn read_node_unary_op_id(&self, file: &mut std::fs::File, sender: &EventLoopProxy<VMToSystemCommand>, op_bytecode: ApicaBytecode) -> Option<Node> {
        let id = match read::read_u32(file, sender) {
            Some(id) => id,
            None => return None,
        };

        match op_bytecode {
            ApicaBytecode::Increment => Some(Node::Increment(NodeIncrement::new(id))),
            ApicaBytecode::LeftIncrement => Some(Node::LeftIncrement(NodeLeftIncrement::new(id))),
            ApicaBytecode::Decrement => Some(Node::Decrement(NodeDecrement::new(id))),
            ApicaBytecode::LeftDecrement => Some(Node::LeftDecrement(NodeLeftDecrement::new(id))),

            _ => {
                sender.send_event(VMToSystemCommand::Log(
                    format!("{}: `{:?}`", errors::EVL_ERROR_UNKNOWN_UNARY_OPERATOR, op_bytecode),
                    constants::COLOR_ERROR
                )).unwrap_or(());
                None
            }
        }
    }

    fn read_node_var_const_call(&self, file: &mut std::fs::File, sender: &EventLoopProxy<VMToSystemCommand>) -> Option<Node> {
        let id = match read::read_u32(file, sender) {
            Some(id) => id,
            None => return None,
        };

        Some(Node::VarConstCall(NodeVarConstCall::new(id)))
    }

    fn read_node_var_const_decl(&self, file: &mut std::fs::File, sender: &EventLoopProxy<VMToSystemCommand>, is_const: bool) -> Option<Node> {
        let id = match read::read_u32(file, sender) {
            Some(id) => id,
            None => return None,
        };

        let value_type = match read::read_type_bytecode(file, sender) {
            Some(value_type) => value_type,
            None => return None,
        };

        let expression_bytecode = match read::read_bytecode(file, sender) {
            Some(expression_bytecode) => expression_bytecode,
            None => return None,
        };

        let expression = match self.read_node(file, sender, expression_bytecode) {
            Some(expression) => expression,
            None => return None,
        };

        Some(if is_const {
            Node::ConstDecl(NodeConstantDeclaration::new(id, value_type, Box::new(expression)))
        } else {
            Node::VarDecl(NodeVariableDeclaration::new(id, value_type, Box::new(expression)))
        })
    }
    
    fn read_node_filled_return(&self, file: &mut std::fs::File, sender: &EventLoopProxy<VMToSystemCommand>) -> Option<Node> {
        let expression_bytecode = match read::read_bytecode(file, sender) { 
            Some(expression_bytecode) => expression_bytecode,
            None => return None,
        };
        
        let expression = match self.read_node(file, sender, expression_bytecode) { 
            Some(expression) => expression,
            None => return None,
        };
        
        Some(Node::FilledReturn(NodeFilledReturn::new(Box::new(expression))))
    }

    fn read_node_for(&self, file: &mut std::fs::File, sender: &EventLoopProxy<VMToSystemCommand>) -> Option<Node> {
        let condition_bytecode = match read::read_bytecode(file, sender) {
            Some(condition_bytecode) => condition_bytecode,
            None => return None,
        };

        let condition = match self.read_node(file, sender, condition_bytecode) {
            Some(condition) => condition,
            None => return None,
        };

        let end_bytecode = match read::read_bytecode(file, sender) {
            Some(end_bytecode) => end_bytecode,
            None => return None,
        };

        let end = match self.read_node(file, sender, end_bytecode) {
            Some(end) => end,
            None => return None,
        };

        let body_bytecode = match read::read_bytecode(file, sender) {
            Some(body_bytecode) => body_bytecode,
            None => return None,
        };

        let body = match self.read_node(file, sender, body_bytecode) {
            Some(body) => body,
            None => return None,
        };

        Some(Node::For(NodeFor::new(Box::new(condition), Box::new(end), Box::new(body))))
    }

    fn read_node_while(&self, file: &mut std::fs::File, sender: &EventLoopProxy<VMToSystemCommand>) -> Option<Node> {
        let condition_bytecode = match read::read_bytecode(file, sender) {
            Some(condition_bytecode) => condition_bytecode,
            None => return None,
        };

        let condition = match self.read_node(file, sender, condition_bytecode) {
            Some(condition) => condition,
            None => return None,
        };

        let body_bytecode = match read::read_bytecode(file, sender) {
            Some(body_bytecode) => body_bytecode,
            None => return None,
        };

        let body = match self.read_node(file, sender, body_bytecode) {
            Some(body) => body,
            None => return None,
        };

        Some(Node::While(NodeWhile::new(Box::new(condition), Box::new(body))))
    }

    fn read_specification_string(&mut self, file: &mut std::fs::File, sender: &EventLoopProxy<VMToSystemCommand>, bytecode: ApicaSpecificationBytecode) -> bool {
        if let Some(data) = read::read_string(file, sender) {
            self.specifications.insert(bytecode, Value::String(ValueString::with_value(data)));
            true
        } else {
            false
        }
    }

    fn read_specification_bool(&mut self, file: &mut std::fs::File, sender: &EventLoopProxy<VMToSystemCommand>, bytecode: ApicaSpecificationBytecode) -> bool {
        if let Some(data) = read::read_u8(file, sender) {
            self.specifications.insert(bytecode, Value::Bool(ValueBool::with_value(data != 0)));
            true
        } else {
            false
        }
    }

    fn read_specification_u32(&mut self, file: &mut std::fs::File, sender: &EventLoopProxy<VMToSystemCommand>, bytecode: ApicaSpecificationBytecode) -> bool {
        if let Some(data) = read::read_u32(file, sender) {
            self.specifications.insert(bytecode, Value::U32(ValueU32::with_value(data)));
            true
        } else {
            false
        }
    }
}