use apica_common::bytecodes::types::ApicaTypeBytecode;
use apica_common::elements::element::Element;
use apica_common::elements::modifier::ElementModifier;
use apica_common::values::null::ValueNull;
use apica_common::values::value::Value;
use crate::vm::evaluator::evaluator::{EvaluationModifier, Evaluator};
use crate::vm::nodes::node::{Node, NodeTrait};

pub struct NodeIf {
    condition: Box<Node>,
    body: Box<Node>,
}

impl NodeIf {
    pub fn new(condition: Box<Node>, body: Box<Node>) -> NodeIf {
        NodeIf { condition, body }
    }
}

impl NodeTrait for NodeIf {
    fn evaluate(&self, evaluator: &mut Evaluator) -> Element {
        let old_modifier = evaluator.modifier;
        evaluator.modifier = EvaluationModifier::NONE;
        
        let mut condition = self.condition.evaluate(evaluator);
        evaluator.modifier = old_modifier;
        
        condition.check_and_convert(ApicaTypeBytecode::Bool);
        if condition.is_error_or_control() {
            condition
        } else {
            if let Value::Bool(condition_result) = condition.get_value()
                && let Some(result) = condition_result.value() && result {
                let body = self.body.evaluate(evaluator);
                if body.is_error_or_control() { return body; }
            }

            Element::new(
                ElementModifier::NONE,
                Value::Null(ValueNull::new())
            )
        }
    }

    #[cfg(debug_assertions)]
    fn show(&self, indent: &mut String) {
        println!("{}NodeIf<>", indent);
        indent.push_str("  ");

        self.condition.show(indent);
        self.body.show(indent);

        indent.pop();
        indent.pop();
    }
}