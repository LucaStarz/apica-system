use apica_common::elements::element::Element;
use apica_common::elements::modifier::ElementModifier;
use apica_common::values::null::ValueNull;
use apica_common::values::value::Value;
use crate::vm::evaluator::evaluator::Evaluator;
use crate::vm::nodes::node::NodeTrait;

pub struct NodeBreak {

}

impl NodeBreak {
    pub fn new() -> NodeBreak {
        NodeBreak {}
    }
}

impl NodeTrait for NodeBreak {
    fn evaluate(&self, _evaluator: &mut Evaluator) -> Element {
        Element::new(
            ElementModifier::BREAK,
            Value::Null(ValueNull::new())
        )
    }

    #[cfg(debug_assertions)]
    fn show(&self, indent: &mut String) {
        println!("{}NodeBreak<>", indent);
    }
}