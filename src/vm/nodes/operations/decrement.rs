use apica_common::elements::element::Element;
use crate::utils::errors;
use crate::vm::evaluator::evaluator::Evaluator;
use crate::vm::nodes::node::NodeTrait;

pub struct NodeDecrement {
    id: u32,
}

impl NodeDecrement {
    pub fn new(id: u32) -> NodeDecrement {
        NodeDecrement { id }
    }
}

impl NodeTrait for NodeDecrement {
    fn evaluate(&self, evaluator: &mut Evaluator) -> Element {
        if let Some(element) = evaluator.get_mut_element(self.id) {
            element.decrement()
        } else {
            errors::access_error()
        }
    }

    #[cfg(debug_assertions)]
    fn show(&self, indent: &mut String) {
        println!("{}NodeDecrement<id: {}>", indent, self.id);
    }
}