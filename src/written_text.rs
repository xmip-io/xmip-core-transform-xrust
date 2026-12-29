//! An `xsl:text` as `xrust` keeps it. `xrust` 2.5 strips an `xsl:text`
//! holding white space alone, which XSLT keeps (XSLT 1.0, section 3.4), and
//! escapes one of XML output twice. An `xsl:value-of` of the same characters
//! it writes right, so each `xsl:text` is given to it as one.

use std::rc::Rc;

use qualname::{NamespaceUri, NcName, QName};
use xrust::item::{Node, NodeType};
use xrust::trees::smite::RNode;
use xrust::value::Value;
use xrust::xdmerror::{Error, ErrorKind};

/// The namespace of XSLT's own elements.
const XSLT: &str = "http://www.w3.org/1999/XSL/Transform";

/// Whether `node` is XSLT's own element `local`.
pub(crate) fn named(node: &RNode, local: &str) -> bool {
    node.name().is_some_and(|name| {
        name.local_name().to_string() == local
            && name
                .namespace_uri()
                .is_some_and(|uri| uri.to_string() == XSLT)
    })
}

/// Every `xsl:text` of `style` made the `xsl:value-of` that writes the same
/// characters, its `disable-output-escaping` with it.
pub(crate) fn kept(style: &RNode) -> Result<(), Error> {
    let texts: Vec<RNode> = style
        .descend_iter()
        .filter(|node| named(node, "text"))
        .collect();
    for mut text in texts {
        // An element inside one is the engine's to refuse, as it stands.
        if text.child_iter().any(|child| child.is_element()) {
            continue;
        }
        let characters: String = text
            .child_iter()
            .filter(|child| child.node_type() == NodeType::Text)
            .map(|child| child.to_string())
            .collect();
        let value = style.new_element(name("value-of", Some(XSLT))?)?;
        let selected = Rc::new(Value::from(literal(&characters)));
        value.add_attribute(style.new_attribute(name("select", None)?, selected)?)?;
        for attribute in text.attribute_iter() {
            value.add_attribute(attribute.deep_copy()?)?;
        }
        text.insert_before(value)?;
        text.pop()?;
    }
    Ok(())
}

/// The name `local`, in `namespace` where one is given.
fn name(local: &str, namespace: Option<&str>) -> Result<QName, Error> {
    let refused = |what: &str| Error::new(ErrorKind::Unknown, format!("'{what}' is not a name"));
    let namespace = namespace
        .map(|uri| NamespaceUri::try_from(uri).map_err(|_invalid| refused(uri)))
        .transpose()?;
    let local = NcName::try_from(local).map_err(|_invalid| refused(local))?;
    Ok(QName::new_from_parts(local, namespace))
}

/// `characters` as an `XPath` 1.0 expression whose value they are: a literal
/// has no escape, so one holding both quotation marks is put together.
fn literal(characters: &str) -> String {
    if !characters.contains('\'') {
        return format!("'{characters}'");
    }
    if !characters.contains('"') {
        return format!("\"{characters}\"");
    }
    let pieces: Vec<String> = characters
        .split('\'')
        .map(|piece| format!("'{piece}'"))
        .collect();
    format!("concat({})", pieces.join(", \"'\", "))
}
