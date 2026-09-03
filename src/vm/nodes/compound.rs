use apica_common::elements::element::Element;
use apica_common::elements::modifier::ElementModifier;
use apica_common::values::null::ValueNull;
use apica_common::values::value::Value;
use crate::vm::evaluator::evaluator::Evaluator;
use crate::vm::nodes::node::{Node, NodeTrait};

pub struct NodeCompound {
    nodes: Vec<Node>,
}

impl NodeCompound {
    pub fn new(nodes: Vec<Node>) -> NodeCompound {
        NodeCompound { nodes }
    }
}

impl NodeTrait for NodeCompound {
    fn evaluate(&self, evaluator: &mut Evaluator) -> Element {
        for node in self.nodes.iter() {
            node.evaluate(evaluator);
        }

        Element::new(
            ElementModifier::NONE,
            Value::Null(ValueNull::new())
        )
    }

    #[cfg(debug_assertions)]
    fn show(&self, indent: &mut String) {
        if indent.is_empty() {
            println!("ROOT");
        } else {
            println!("{}NodeCompound<>", indent);
        }

        indent.push_str("  ");
        for node in self.nodes.iter() {
            node.show(indent);
        }
        
        indent.pop();
        indent.pop();
    }
}