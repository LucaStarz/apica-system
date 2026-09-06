use apica_common::elements::element::Element;
use apica_common::elements::modifier::ElementModifier;
use crate::vm::evaluator::evaluator::Evaluator;
use crate::vm::nodes::node::{Node, NodeTrait};

pub struct NodeFilledReturn {
    expression: Box<Node>,
}

impl NodeFilledReturn {
    pub fn new(expression: Box<Node>) -> NodeFilledReturn {
        NodeFilledReturn { expression }
    }
}

impl NodeTrait for NodeFilledReturn {
    fn evaluate(&self, evaluator: &mut Evaluator) -> Element {
        let mut result = self.expression.evaluate(evaluator);
        result.modifier.insert(ElementModifier::RETURN);
        result
    }

    #[cfg(debug_assertions)]
    fn show(&self, indent: &mut String) {
        println!("{}NodeFilledReturn<>", indent);
        indent.push_str("  ");
        
        self.expression.show(indent);
        indent.pop();
        indent.pop();
    }
}