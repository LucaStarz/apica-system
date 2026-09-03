use apica_common::bytecodes::types::ApicaTypeBytecode;
use apica_common::elements::element::Element;
use apica_common::values::value::Value;
use crate::vm::evaluator::evaluator::{EvaluationModifier, Evaluator};
use crate::vm::nodes::node::{Node, NodeTrait};

pub struct NodeTernaryOperation {
    condition: Box<Node>,
    true_expression: Box<Node>,
    false_expression: Box<Node>,
}

impl NodeTernaryOperation {
    pub fn new(condition: Box<Node>, true_expression: Box<Node>, false_expression: Box<Node>) -> NodeTernaryOperation {
        NodeTernaryOperation { condition, true_expression, false_expression }
    }
}

impl NodeTrait for NodeTernaryOperation {
    fn evaluate(&self, evaluator: &mut Evaluator) -> Element {
        let old_modifier = evaluator.modifier;
        evaluator.modifier = EvaluationModifier::NONE;
        
        let mut condition = self.condition.evaluate(evaluator);
        evaluator.modifier = old_modifier;
        
        condition.check_and_convert(ApicaTypeBytecode::Bool);
        if condition.is_error_or_control() { return condition; }

        if let Value::Bool(condition_result) = condition.get_value()
            && let Some(result) = condition_result.value() && result {
            self.true_expression.evaluate(evaluator)
        } else {
            self.false_expression.evaluate(evaluator)
        }
    }

    #[cfg(debug_assertions)]
    fn show(&self, indent: &mut String) {
        println!("{}NodeTernaryOperation<>", indent);
        indent.push_str("  ");

        self.condition.show(indent);
        self.true_expression.show(indent);
        self.false_expression.show(indent);

        indent.pop();
        indent.pop();
    }
}