use apica_common::elements::element::Element;
use crate::vm::evaluator::evaluator::Evaluator;
use crate::vm::nodes::node::{Node, NodeTrait};

pub struct NodeBitwiseXor {
    left: Box<Node>,
    right: Box<Node>,
}

impl NodeBitwiseXor {
    pub fn new(left: Box<Node>, right: Box<Node>) -> NodeBitwiseXor {
        NodeBitwiseXor { left, right }
    }
}

impl NodeTrait for NodeBitwiseXor {
    fn evaluate(&self, evaluator: &mut Evaluator) -> Element {
        let left = self.left.evaluate(evaluator);
        if left.is_error_or_control() { return left; }

        let right = self.right.evaluate(evaluator);
        if right.is_error_or_control() { return right; }

        left.bitwise_xor(&right)
    }

    #[cfg(debug_assertions)]
    fn show(&self, indent: &mut String) {
        println!("{}NodeBitwiseXor<>", indent);
        indent.push_str("  ");

        self.left.show(indent);
        self.right.show(indent);
        indent.pop();
        indent.pop();
    }
}