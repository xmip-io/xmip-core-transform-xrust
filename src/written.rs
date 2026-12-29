//! What a stylesheet's `xsl:output` asks for, and a result written as text.

use xrust::item::{Item, Node, NodeType, Sequence};
use xrust::trees::smite::RNode;

use crate::written_text::named;

/// Whether the stylesheet `style` asks for text: its last `xsl:output`
/// naming a `method` decides (XSLT 1.0, section 16). An import stands ahead
/// of what imports it, so the importing stylesheet's word is the last.
pub(crate) fn is_text(style: &RNode) -> bool {
    style
        .child_iter()
        .filter(RNode::is_element)
        .flat_map(|root| root.child_iter())
        .filter(|declared| named(declared, "output"))
        .filter_map(|output| {
            output
                .attribute_iter()
                .find(|attribute| attribute.to_prefixed_name() == "method")
        })
        .last()
        .is_some_and(|method| method.value().to_string().trim() == "text")
}

/// `sequence` as text output: the characters of its text nodes in document
/// order, unescaped, and nothing of an element, a comment or a processing
/// instruction (XSLT 1.0, section 16.3).
pub(crate) fn text(sequence: &Sequence<RNode>) -> String {
    let mut written = String::new();
    for item in sequence {
        match item {
            Item::Node(node) if node.node_type() == NodeType::Text => {
                written.push_str(&node.to_string());
            }
            Item::Node(node) => node
                .descend_iter()
                .filter(|below| below.node_type() == NodeType::Text)
                .for_each(|below| written.push_str(&below.to_string())),
            Item::Value(value) => written.push_str(&value.to_string()),
            Item::Function => {}
        }
    }
    written
}
