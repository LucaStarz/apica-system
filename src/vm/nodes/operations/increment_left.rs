use apica_common::elements::element::Element;
use crate::utils::errors;
use crate::vm::evaluator::evaluator::Evaluator;
use crate::vm::nodes::node::NodeTrait;

pub struct NodeLeftIncrement {
    id: u32,
}

impl NodeLeftIncrement {
    pub fn new(id: u32) -> NodeLeftIncrement {
        NodeLeftIncrement { id }
    }
}

impl NodeTrait for NodeLeftIncrement {
    fn evaluate(&self, evaluator: &mut Evaluator) -> Element {
        if let Some(element) = evaluator.get_mut_element(self.id) {
            element.left_increment()
        } else {
            errors::access_error()
        }
    }

    #[cfg(debug_assertions)]
    fn show(&self, indent: &mut String) {
        println!("{}NodeLeftIncrement<id: {}>", indent, self.id);
    }
}