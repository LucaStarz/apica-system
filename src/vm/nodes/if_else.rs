use apica_common::bytecodes::types::ApicaTypeBytecode;
use apica_common::elements::element::Element;
use apica_common::elements::modifier::ElementModifier;
use apica_common::values::null::ValueNull;
use apica_common::values::value::Value;
use crate::vm::evaluator::evaluator::{EvaluationModifier, Evaluator};
use crate::vm::nodes::node::{Node, NodeTrait};

pub struct NodeIfElse {
    condition: Box<Node>,
    if_body: Box<Node>,
    else_body: Box<Node>,
}

impl NodeIfElse {
    pub fn new(condition: Box<Node>, if_body: Box<Node>, else_body: Box<Node>) -> NodeIfElse {
        NodeIfElse { condition, if_body, else_body }
    }
}

impl NodeTrait for NodeIfElse {
    fn evaluate(&self, evaluator: &mut Evaluator) -> Element {
        let old_modifier = evaluator.modifier;
        evaluator.modifier = EvaluationModifier::NONE;
        
        let mut condition = self.condition.evaluate(evaluator);
        evaluator.modifier = old_modifier;
        
        condition.check_and_convert(ApicaTypeBytecode::Bool);
        if condition.is_error_or_control() { return condition; }

        if let Value::Bool(condition_result) = condition.get_value() {
            if let Some(result) = condition_result.value() && result {
                let if_body = self.if_body.evaluate(evaluator);
                if if_body.is_error_or_control() { return if_body; }
                
            } else {
                let else_body = self.else_body.evaluate(evaluator);
                if else_body.is_error_or_control() { return else_body; }
            }
        }

        Element::new(
            ElementModifier::NONE,
            Value::Null(ValueNull::new())
        )
    }

    #[cfg(debug_assertions)]
    fn show(&self, indent: &mut String) {
        println!("{}NodeIfElse<>", indent);
        indent.push_str("  ");

        self.condition.show(indent);
        self.if_body.show(indent);
        self.else_body.show(indent);

        indent.pop();
        indent.pop();
    }
}