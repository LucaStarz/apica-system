use apica_common::bytecodes::types::ApicaTypeBytecode;
use apica_common::elements::element::Element;
use apica_common::elements::modifier::ElementModifier;
use apica_common::values::null::ValueNull;
use apica_common::values::value::Value;
use crate::vm::evaluator::evaluator::{EvaluationModifier, Evaluator};
use crate::vm::nodes::node::{Node, NodeTrait};

pub struct NodeConstantDeclaration {
    id: u32,
    value_type: ApicaTypeBytecode,
    expression: Box<Node>,
}

impl NodeConstantDeclaration {
    pub fn new(id: u32, value_type: ApicaTypeBytecode, expression: Box<Node>) -> NodeConstantDeclaration {
        NodeConstantDeclaration { id, value_type, expression }
    }
}

impl NodeTrait for NodeConstantDeclaration {
    fn evaluate(&self, evaluator: &mut Evaluator) -> Element {
        let old_modifier = evaluator.modifier;
        evaluator.modifier = EvaluationModifier::NONE;

        let mut result = self.expression.evaluate(evaluator);
        evaluator.modifier = old_modifier;

        result.check_and_convert(self.value_type);
        if result.is_error_or_control() {
            result
        } else {
            result.modifier.insert(ElementModifier::CONST);
            evaluator.set_element(self.id, result);

            Element::new(
                ElementModifier::NONE,
                Value::Null(ValueNull::new())
            )
        }
    }

    #[cfg(debug_assertions)]
    fn show(&self, indent: &mut String) {
        println!("{}NodeConstantDeclaration<id: {}, type: {:?}>", indent, self.id, self.value_type);
        indent.push_str("  ");

        self.expression.show(indent);
        indent.pop();
        indent.pop();
    }
}