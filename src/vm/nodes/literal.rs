use apica_common::elements::element::Element;
use apica_common::elements::modifier::ElementModifier;
use apica_common::values::value::{Value, ValueTrait};
use crate::vm::evaluator::evaluator::Evaluator;
use crate::vm::nodes::node::NodeTrait;

pub struct NodeLiteral {
    value: Value
}

impl NodeLiteral {
    pub fn new(value: Value) -> NodeLiteral {
        NodeLiteral { value }
    }
}

impl NodeTrait for NodeLiteral {
    fn evaluate(&self, _evaluator: &mut Evaluator) -> Element {
        Element::new(
            ElementModifier::NONE,
            self.value.copy()
        )
    }

    #[cfg(debug_assertions)]
    fn show(&self, indent: &mut String) {
        print!("{}NodeLiteral<val: ", indent);
        self.value.show('\0');
        println!(">");
    }
}