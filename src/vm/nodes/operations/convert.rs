use apica_common::elements::element::Element;
use apica_common::elements::modifier::ElementModifier;
use apica_common::values::stack_trace::ValueStackTrace;
use apica_common::values::value::Value;
use crate::vm::evaluator::evaluator::Evaluator;
use crate::vm::nodes::node::{Node, NodeTrait};

pub struct NodeConversion {
    left: Box<Node>,
    right: Box<Node>,
}

impl NodeConversion {
    pub fn new(left: Box<Node>, right: Box<Node>) -> NodeConversion {
        NodeConversion { left, right }
    }
}

impl NodeTrait for NodeConversion {
    fn evaluate(&self, evaluator: &mut Evaluator) -> Element {
        let left = self.left.evaluate(evaluator);
        if left.is_error_or_control() { return left; }

        let right = self.right.evaluate(evaluator);
        if right.is_error_or_control() { return right; }
        
        if let Value::Type(value_type) = right.get_value() && let to = value_type.value() {
            left.convert(to)
        } else {
            Element::new(
                ElementModifier::ERROR,
                Value::StackTrace(Box::new(ValueStackTrace::with_details(
                    String::from("ConversionError"),
                    String::from("`as` right operand should be a valid type"),
                )))
            )
        }
    }

    #[cfg(debug_assertions)]
    fn show(&self, indent: &mut String) {
        println!("{}NodeConversion<>", indent);
        indent.push_str("  ");

        self.left.show(indent);
        self.right.show(indent);
        indent.pop();
        indent.pop();
    }
}