use apica_common::elements::element::Element;
use apica_common::elements::modifier::ElementModifier;
use apica_common::values::stack_trace::ValueStackTrace;
use apica_common::values::value::Value;
use crate::vm::evaluator::evaluator::Evaluator;
use crate::vm::nodes::node::NodeTrait;

pub struct NodeVarConstCall {
    id: u32,
}

impl NodeVarConstCall {
    pub fn new(id: u32) -> NodeVarConstCall {
        NodeVarConstCall { id }
    }
}

impl NodeTrait for NodeVarConstCall {
    fn evaluate(&self, evaluator: &mut Evaluator) -> Element {
        if let Some(element) = evaluator.get_element(self.id) {
            element
        } else {
            Element::new(
                ElementModifier::ERROR,
                Value::StackTrace(Box::new(ValueStackTrace::with_details(
                    String::from("AccessError"),
                    String::from("A call to an undefined variable or constant was found")
                )))
            )
        }
    }

    #[cfg(debug_assertions)]
    fn show(&self, indent: &mut String) {
        println!("{}NodeVarConstCall<id: {}>", indent, self.id);
    }
}