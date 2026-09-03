use apica_common::elements::element::Element;
use crate::vm::evaluator::evaluator::Evaluator;
use crate::vm::nodes::node::{Node, NodeTrait};

pub struct NodeUnaryNot {
    operand: Box<Node>,
}

impl NodeUnaryNot {
    pub fn new(operand: Box<Node>) -> NodeUnaryNot {
        NodeUnaryNot { operand }
    }
}

impl NodeTrait for NodeUnaryNot {
    fn evaluate(&self, evaluator: &mut Evaluator) -> Element {
        let operand = self.operand.evaluate(evaluator);
        if operand.is_error_or_control() { return operand; }
        
        operand.unary_not()
    }

    #[cfg(debug_assertions)]
    fn show(&self, indent: &mut String) {
        println!("{}NodeNot<>", indent);
        indent.push_str("  ");
        
        self.operand.show(indent);
        indent.pop();
        indent.pop();
    }
}