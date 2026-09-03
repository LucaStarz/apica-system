use apica_common::elements::element::Element;
use crate::vm::evaluator::evaluator::Evaluator;
use crate::vm::nodes::node::{Node, NodeTrait};

pub struct NodeGreaterThan {
    left: Box<Node>,
    right: Box<Node>,
}

impl NodeGreaterThan {
    pub fn new(left: Box<Node>, right: Box<Node>) -> NodeGreaterThan {
        NodeGreaterThan { left, right }
    }
}

impl NodeTrait for NodeGreaterThan {
    fn evaluate(&self, evaluator: &mut Evaluator) -> Element {
        let left = self.left.evaluate(evaluator);
        if left.is_error_or_control() { return left; }

        let right = self.right.evaluate(evaluator);
        if right.is_error_or_control() { return right; }

        left.greater_than(&right)
    }

    #[cfg(debug_assertions)]
    fn show(&self, indent: &mut String) {
        println!("{}NodeGreaterThan<>", indent);
        indent.push_str("  ");

        self.left.show(indent);
        self.right.show(indent);
        indent.pop();
        indent.pop();
    }
}