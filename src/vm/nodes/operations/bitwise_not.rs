use apica_common::elements::element::Element;
use crate::vm::evaluator::evaluator::Evaluator;
use crate::vm::nodes::node::{Node, NodeTrait};

pub struct NodeBitwiseNot {
    operand: Box<Node>,
}

impl NodeBitwiseNot {
    pub fn new(operand: Box<Node>) -> NodeBitwiseNot {
        NodeBitwiseNot { operand }
    }
}

impl NodeTrait for NodeBitwiseNot {
    fn evaluate(&self, evaluator: &mut Evaluator) -> Element {
        let operand = self.operand.evaluate(evaluator);
        if operand.is_error_or_control() { return operand; }

        operand.bitwise_not()
    }

    #[cfg(debug_assertions)]
    fn show(&self, indent: &mut String) {
        println!("{}NodeBitwiseNot<>", indent);
        indent.push_str("  ");

        self.operand.show(indent);
        indent.pop();
        indent.pop();
    }
}