use apica_common::elements::element::Element;
use crate::utils::errors;
use crate::vm::evaluator::evaluator::Evaluator;
use crate::vm::nodes::node::NodeTrait;

pub struct NodeLeftDecrement {
    id: u32,
}

impl NodeLeftDecrement {
    pub fn new(id: u32) -> NodeLeftDecrement {
        NodeLeftDecrement { id }
    }
}

impl NodeTrait for NodeLeftDecrement {
    fn evaluate(&self, evaluator: &mut Evaluator) -> Element {
        if let Some(element) = evaluator.get_mut_element(self.id) {
            element.left_decrement()
        } else {
            errors::access_error()
        }
    }

    #[cfg(debug_assertions)]
    fn show(&self, indent: &mut String) {
        println!("{}NodeLeftDecrement<id: {}>", indent, self.id);
    }
}