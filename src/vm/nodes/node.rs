use crate::vm::evaluator::evaluator::Evaluator;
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
use apica_common::elements::element::Element;
use crate::vm::nodes::control_flow::filled_return::NodeFilledReturn;
use crate::vm::nodes::operations::bitwise_and::NodeBitwiseAnd;
use crate::vm::nodes::operations::bitwise_or::NodeBitwiseOr;
use crate::vm::nodes::operations::bitwise_xor::NodeBitwiseXor;
use crate::vm::nodes::operations::equals::NodeEquals;
use crate::vm::nodes::operations::not_equals::NodeNotEquals;

pub trait NodeTrait {
    fn evaluate(&self, evaluator: &mut Evaluator) -> Element;

    #[cfg(debug_assertions)]
    fn show(&self, indent: &mut String);
}

pub enum Node {
    Add(NodeAddition),
    Assign(NodeAssignation),
    BitwiseAnd(NodeBitwiseAnd),
    BitwiseNot(NodeBitwiseNot),
    BitwiseOr(NodeBitwiseOr),
    BitwiseXor(NodeBitwiseXor),
    BlankReturn(NodeBlankReturn),
    Break(NodeBreak),
    BuiltinFunctionCall(NodeBuiltinFunctionCall),
    Compound(NodeCompound),
    ConstDecl(NodeConstantDeclaration),
    Continue(NodeContinue),
    Convert(NodeConversion),
    Decrement(NodeDecrement),
    Equals(NodeEquals),
    FilledReturn(NodeFilledReturn),
    For(NodeFor),
    GreaterThan(NodeGreaterThan),
    GreaterEquals(NodeGreaterEquals),
    If(NodeIf),
    IfElse(NodeIfElse),
    Increment(NodeIncrement),
    LeftDecrement(NodeLeftDecrement),
    LeftIncrement(NodeLeftIncrement),
    LessThan(NodeLessThan),
    LessEquals(NodeLessEquals),
    Literal(NodeLiteral),
    NoOp(NodeNoOperation),
    NotEquals(NodeNotEquals),
    Multiply(NodeMultiply),
    Subtract(NodeSubtraction),
    TernaryOp(NodeTernaryOperation),
    UnaryNot(NodeUnaryNot),
    VarConstCall(NodeVarConstCall),
    VarDecl(NodeVariableDeclaration),
    While(NodeWhile),
}

impl NodeTrait for Node {
    fn evaluate(&self, evaluator: &mut Evaluator) -> Element {
        match self {
            Node::Add(n) => n.evaluate(evaluator),
            Node::Assign(n) => n.evaluate(evaluator),
            Node::BitwiseAnd(n) => n.evaluate(evaluator),
            Node::BitwiseNot(n) => n.evaluate(evaluator),
            Node::BitwiseOr(n) => n.evaluate(evaluator),
            Node::BitwiseXor(n) => n.evaluate(evaluator),
            Node::BlankReturn(n) => n.evaluate(evaluator),
            Node::Break(n) => n.evaluate(evaluator),
            Node::BuiltinFunctionCall(n) => n.evaluate(evaluator),
            Node::Compound(n) => n.evaluate(evaluator),
            Node::ConstDecl(n) => n.evaluate(evaluator),
            Node::Continue(n) => n.evaluate(evaluator),
            Node::Convert(n) => n.evaluate(evaluator),
            Node::Decrement(n) => n.evaluate(evaluator),
            Node::Equals(n) => n.evaluate(evaluator),
            Node::FilledReturn(n) => n.evaluate(evaluator),
            Node::For(n) => n.evaluate(evaluator),
            Node::GreaterThan(n) => n.evaluate(evaluator),
            Node::GreaterEquals(n) => n.evaluate(evaluator),
            Node::If(n) => n.evaluate(evaluator),
            Node::IfElse(n) => n.evaluate(evaluator),
            Node::Increment(n) => n.evaluate(evaluator),
            Node::LeftDecrement(n) => n.evaluate(evaluator),
            Node::LeftIncrement(n) => n.evaluate(evaluator),
            Node::LessThan(n) => n.evaluate(evaluator),
            Node::LessEquals(n) => n.evaluate(evaluator),
            Node::Literal(n) => n.evaluate(evaluator),
            Node::NoOp(n) => n.evaluate(evaluator),
            Node::NotEquals(n) => n.evaluate(evaluator),
            Node::Multiply(n) => n.evaluate(evaluator),
            Node::Subtract(n) => n.evaluate(evaluator),
            Node::TernaryOp(n) => n.evaluate(evaluator),
            Node::UnaryNot(n) => n.evaluate(evaluator),
            Node::VarConstCall(n) => n.evaluate(evaluator),
            Node::VarDecl(n) => n.evaluate(evaluator),
            Node::While(n) => n.evaluate(evaluator),
        }
    }

    #[cfg(debug_assertions)]
    fn show(&self, indent: &mut String) {
        match self {
            Node::Add(n) => n.show(indent),
            Node::Assign(n) => n.show(indent),
            Node::BitwiseAnd(n) => n.show(indent),
            Node::BitwiseNot(n) => n.show(indent),
            Node::BitwiseOr(n) => n.show(indent),
            Node::BitwiseXor(n) => n.show(indent),
            Node::BlankReturn(n) => n.show(indent),
            Node::Break(n) => n.show(indent),
            Node::BuiltinFunctionCall(n) => n.show(indent),
            Node::Compound(n) => n.show(indent),
            Node::ConstDecl(n) => n.show(indent),
            Node::Continue(n) => n.show(indent),
            Node::Convert(n) => n.show(indent),
            Node::Decrement(n) => n.show(indent),
            Node::Equals(n) => n.show(indent),
            Node::FilledReturn(n) => n.show(indent),
            Node::For(n) => n.show(indent),
            Node::GreaterThan(n) => n.show(indent),
            Node::GreaterEquals(n) => n.show(indent),
            Node::If(n) => n.show(indent),
            Node::IfElse(n) => n.show(indent),
            Node::Increment(n) => n.show(indent),
            Node::LeftDecrement(n) => n.show(indent),
            Node::LeftIncrement(n) => n.show(indent),
            Node::LessThan(n) => n.show(indent),
            Node::LessEquals(n) => n.show(indent),
            Node::Literal(n) => n.show(indent),
            Node::NoOp(n) => n.show(indent),
            Node::NotEquals(n) => n.show(indent),
            Node::Multiply(n) => n.show(indent),
            Node::Subtract(n) => n.show(indent),
            Node::TernaryOp(n) => n.show(indent),
            Node::UnaryNot(n) => n.show(indent),
            Node::VarConstCall(n) => n.show(indent),
            Node::VarDecl(n) => n.show(indent),
            Node::While(n) => n.show(indent),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::vm::nodes::node::Node;

    #[test]
    fn test_node_size() {
        assert!(size_of::<Node>() <= 32, "Node size should not exceed 32 bytes (currently: {})", size_of::<Node>());
    }
}