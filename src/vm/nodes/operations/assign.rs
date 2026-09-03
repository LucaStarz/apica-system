use apica_common::elements::element::Element;
use crate::utils::errors;
use crate::vm::evaluator::evaluator::Evaluator;
use crate::vm::nodes::node::{Node, NodeTrait};

pub struct NodeAssignation {
    left: u32,
    right: Box<Node>,
}

impl NodeAssignation {
    pub fn new(left: u32, right: Box<Node>) -> NodeAssignation {
        NodeAssignation { left, right }
    }
}

impl NodeTrait for NodeAssignation {
    fn evaluate(&self, evaluator: &mut Evaluator) -> Element {
        let right = self.right.evaluate(evaluator);
        if right.is_error_or_control() { return right; }

        if let Some(element) = evaluator.get_mut_element(self.left) {
            element.assign(&right)
        } else {
            errors::access_error()
        }
    }

    #[cfg(debug_assertions)]
    fn show(&self, indent: &mut String) {
        println!("{}NodeAssignation<left_id: {}>", indent, self.left);
        indent.push_str("  ");

        self.right.show(indent);
        indent.pop();
        indent.pop();
    }
}