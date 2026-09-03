use apica_common::elements::element::Element;
use crate::utils::errors;
use crate::vm::evaluator::evaluator::Evaluator;
use crate::vm::nodes::node::NodeTrait;

pub struct NodeIncrement {
    id: u32,   
}

impl NodeIncrement {
    pub fn new(id: u32) -> NodeIncrement {
        NodeIncrement { id }
    }
}

impl NodeTrait for NodeIncrement {
    fn evaluate(&self, evaluator: &mut Evaluator) -> Element {
        if let Some(element) = evaluator.get_mut_element(self.id) {
            element.increment()
        } else {
            errors::access_error()   
        }
    }

    #[cfg(debug_assertions)]
    fn show(&self, indent: &mut String) {
        println!("{}NodeIncrement<id: {}>", indent, self.id);
    }
}