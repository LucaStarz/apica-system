use apica_common::bytecodes::types::ApicaTypeBytecode;
use apica_common::elements::element::Element;
use apica_common::elements::modifier::ElementModifier;
use apica_common::values::null::ValueNull;
use apica_common::values::value::Value;
use crate::vm::evaluator::evaluator::{EvaluationModifier, Evaluator};
use crate::vm::nodes::node::{Node, NodeTrait};

pub struct NodeFor {
    condition: Box<Node>,
    end: Box<Node>,
    body: Box<Node>,
}

impl NodeFor {
    pub fn new(condition: Box<Node>, end: Box<Node>, body: Box<Node>) -> NodeFor {
        NodeFor { condition, end, body }
    }
}

impl NodeTrait for NodeFor {
    fn evaluate(&self, evaluator: &mut Evaluator) -> Element {
        let old_modifier = evaluator.modifier;
        loop {
            if !evaluator.is_vm_running() { break; }
            
            evaluator.modifier = EvaluationModifier::NONE;
            let mut condition = self.condition.evaluate(evaluator);
            evaluator.modifier = old_modifier;
            
            condition.check_and_convert(ApicaTypeBytecode::Bool);
            if condition.is_error_or_control() { return condition; }
            
            if let Value::Bool(condition_result) = condition.get_value()
                && let Some(result) = condition_result.value() && result {
                let body = self.body.evaluate(evaluator);
                if body.is_error_or_control() {
                    if body.modifier.contains(ElementModifier::BREAK) { break; }
                    else if !body.modifier.contains(ElementModifier::CONTINUE) { return body; }
                }
                
                let end = self.end.evaluate(evaluator);
                if end.is_error_or_control() { return end; }
            } else { break; }
        }
        
        Element::new(
            ElementModifier::NONE,
            Value::Null(ValueNull::new())
        )
    }

    #[cfg(debug_assertions)]
    fn show(&self, indent: &mut String) {
        println!("{}NodeFor<>", indent);
        indent.push_str("  ");
        
        self.condition.show(indent);
        self.end.show(indent);
        self.body.show(indent);
        
        indent.pop();
        indent.pop();
    }
}