#![forbid(unsafe_code)]
// It hands the document a Party sent to xrust's parser, and reads nothing
// of it by index or by sum itself; held to that (rust-design rule 13).
#![warn(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

//! The xrust XSLT engine — a technology of `xmip-core-transform`, the first
//! engine the Stylesheet unit chooses among (the owner, 2026-10-22: *There
//! are many XSLT transform engines, versions, let the end user choose*).
//!
//! `xrust` (Apache-2.0) implements XSLT 1.0 over the XDM 3.1 data model;
//! a step asking for a later version through it is refused when it is
//! opened. Its trees are built on `Rc`, so a compiled stylesheet lives on
//! the thread that uses it: it is compiled when its step is opened, which
//! refuses a stylesheet that does not compile, and once more on each thread
//! that applies it, never per Message. A stylesheet its step let go is let
//! go on each thread at that thread's next apply.
//!
//! Offline (ADR-0045, amendment 2026-10-22): `xrust` reads nothing itself
//! and asks its caller for every document an `xsl:include`, `xsl:import`
//! or `document()` names. This engine answers from the stylesheet's own
//! folder and below alone, and refuses every other address — `http:`,
//! `https:` and anything not a file there — in words, before anything is
//! read.

use std::cell::RefCell;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};

use transform::TransformError;
use transform::stylesheet::{CompiledStylesheet, StylesheetEngine};
use url::Url;
use xrust::item::{Item, Node, Sequence, SequenceTrait};
use xrust::parser::ParseError;
use xrust::transform::context::{Context, StaticContextBuilder};
use xrust::transform::external::External;
use xrust::trees::smite::RNode;
use xrust::value::Value;
use xrust::xdmerror::{Error, ErrorKind};

/// The engine, as a step's `engine` names it: `xrust`.
#[derive(Debug)]
pub struct Xrust;

impl StylesheetEngine for Xrust {
    fn name(&self) -> &'static str {
        "xrust"
    }

    fn versions(&self) -> &'static [&'static str] {
        &["1.0"]
    }

    fn compile(
        &self,
        stylesheet: &str,
        place: &Path,
    ) -> Result<Box<dyn CompiledStylesheet>, TransformError> {
        // A file named alone has the empty path for its parent, which is
        // the working folder as much as no parent is.
        let folder = place
            .parent()
            .filter(|parent| !parent.is_empty())
            .unwrap_or_else(|| Path::new("."))
            .canonicalize()
            .map_err(|failed| {
                TransformError::new(format!("the stylesheet's folder cannot be read: {failed}"))
            })?;
        let compiled = Compiled {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            held: Arc::new(()),
            stylesheet: stylesheet.to_string(),
            folder,
        };
        compiled.context()?;
        Ok(Box::new(compiled))
    }
}

/// The next compiled stylesheet's number, by which each thread keeps its
/// own compilation of it.
static NEXT: AtomicU64 = AtomicU64::new(1);

thread_local! {
    /// Each stylesheet this thread applied, compiled once on it.
    static COMPILED: RefCell<HashMap<u64, Compilation>> = RefCell::new(HashMap::new());
}

/// A stylesheet compiled on one thread, beside what tells whether its step
/// still holds it.
struct Compilation {
    held: Weak<()>,
    context: Context<RNode>,
}

/// A stylesheet, compiled once on each thread that applies it.
struct Compiled {
    id: u64,
    /// Held for as long as the step holds the stylesheet: each thread's
    /// compilation watches it, and is let go once it is gone.
    held: Arc<()>,
    stylesheet: String,
    folder: PathBuf,
}

impl Compiled {
    fn context(&self) -> Result<Context<RNode>, TransformError> {
        let base = Url::from_directory_path(&self.folder).ok();
        let style = document(&self.stylesheet).map_err(|failed| refused(&failed))?;
        xrust::xslt::from_document(style, base, document, |asked| external(&self.folder, asked))
            .map_err(|failed| refused(&failed))
    }
}

/// What xrust refused, in its own words.
fn refused(failed: &Error) -> TransformError {
    TransformError::new(failed.to_string())
}

impl CompiledStylesheet for Compiled {
    fn apply(&self, input: &mut dyn Read, output: &mut dyn Write) -> Result<(), TransformError> {
        let mut source = String::new();
        input.read_to_string(&mut source).map_err(|failed| {
            TransformError::new(format!("the document is not UTF-8 text: {failed}"))
        })?;
        let source = document(&source)
            .map_err(|failed| TransformError::new(format!("the document: {failed}")))?;
        let written = COMPILED.with_borrow_mut(|compiled| -> Result<String, TransformError> {
            // The compilations of stylesheets their steps let go are let go.
            compiled.retain(|_, compilation| compilation.held.strong_count() > 0);
            let Compilation { context, .. } = match compiled.entry(self.id) {
                Entry::Occupied(found) => found.into_mut(),
                Entry::Vacant(vacant) => vacant.insert(Compilation {
                    held: Arc::downgrade(&self.held),
                    context: self.context()?,
                }),
            };
            context.context(vec![Item::Node(source)], 0);
            context.result_document(RNode::new_document());
            let mut statics = StaticContextBuilder::new()
                .message(|_| Ok(()))
                .parser(|text: &str| document(text))
                .external(|asked: &External| external(&self.folder, asked))
                .build();
            let sequence = context
                .evaluate(&mut statics)
                .map_err(|failed| refused(&failed))?;
            Ok(sequence.to_xml())
        })?;
        output
            .write_all(written.as_bytes())
            .and_then(|()| output.flush())
            .map_err(|failed| {
                TransformError::new(format!("the result could not be written: {failed}"))
            })
    }
}

/// `text` parsed as an XML document.
fn document(text: &str) -> Result<RNode, Error> {
    // Bound nesting before entering the recursive parser, including
    // stylesheets and included documents. The codec keeps only open tags.
    codec::xml::well_formed(text.as_bytes())
        .map_err(|why| Error::new(ErrorKind::Unknown, why.to_string()))?
        .map_err(|why| Error::new(ErrorKind::Unknown, why.to_string()))?;
    let document = RNode::new_document();
    xrust::parser::xml::parse(
        Rc::clone(&document),
        text,
        Some(|_: &_| {
            Err(ParseError::MissingNameSpace {
                prefix: None,
                nsuri: None,
                message: Some("a prefix that names no namespace".to_string()),
            })
        }),
    )?;
    Ok(document)
}

/// What a stylesheet asks for outside itself: the document an `xsl:include`,
/// `xsl:import` or `document()` names, parsed, or the text `unparsed-text()`
/// names, each read from `folder` or below it alone; anything else it can
/// ask for, an environment variable or a collection among them, is refused
/// in words.
fn external(folder: &Path, asked: &External) -> Result<Sequence<RNode>, Error> {
    match asked {
        External::Doc(url) => Ok(vec![Item::Node(document(&local(folder, url)?)?)]),
        External::UnparsedText(url) => {
            Ok(vec![Item::Value(Rc::new(Value::from(local(folder, url)?)))])
        }
        other => Err(Error::new(
            ErrorKind::Unknown,
            format!("{other:?} is not read: a stylesheet reads files beside it alone"),
        )),
    }
}

/// The text a stylesheet names at `url`, read from `folder` or below it
/// alone; any other address is refused, never fetched.
fn local(folder: &Path, url: &Url) -> Result<String, Error> {
    let refused = |why: &str| Error::new(ErrorKind::Unknown, format!("'{url}' {why}"));
    if url.scheme() != "file" {
        return Err(refused(
            "is not read: Xmip fetches nothing over a network (ADR-0045); \
             put it beside the stylesheet",
        ));
    }
    let path = url
        .to_file_path()
        .map_err(|_no_file| refused("names no file"))?
        .canonicalize()
        .map_err(|failed| refused(&format!("names no file there is: {failed}")))?;
    if !path.starts_with(folder) {
        return Err(refused("lies outside the stylesheet's folder"));
    }
    std::fs::read_to_string(&path).map_err(|failed| refused(&format!("cannot be read: {failed}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    use file::temporary::Folder;

    #[test]
    fn excessive_nesting_is_refused_before_recursive_parsing() {
        let levels = codec::depth::MAX_DEPTH + 1;
        let xml = format!("{}{}", "<n>".repeat(levels), "</n>".repeat(levels));
        assert!(document(&xml).is_err());
    }

    const STYLESHEET: &str = "<xsl:stylesheet version='1.0' \
xmlns:xsl='http://www.w3.org/1999/XSL/Transform'>\
<xsl:template match='/'><Invoice><xsl:apply-templates select='Order/Id'/></Invoice>\
</xsl:template>\
<xsl:template match='Id'><Number><xsl:value-of select='.'/></Number></xsl:template>\
</xsl:stylesheet>";

    fn applied(
        compiled: &dyn CompiledStylesheet,
        document: &str,
    ) -> Result<String, TransformError> {
        let mut written = Vec::new();
        compiled.apply(&mut document.as_bytes(), &mut written)?;
        Ok(String::from_utf8_lossy_owned(written))
    }

    #[test]
    fn a_stylesheet_compiles_once_and_transforms_on_any_thread() {
        let folder = Folder::new("xrust-apply");
        let place = folder.join("invoice.xsl");
        let compiled = Xrust
            .compile(STYLESHEET, &place)
            .expect("the stylesheet should compile");
        assert_eq!(
            applied(&*compiled, "<Order><Id>A-1</Id></Order>")
                .expect("the stylesheet should apply"),
            "<Invoice><Number>A-1</Number></Invoice>"
        );
        let compiled: Arc<dyn CompiledStylesheet> = compiled.into();
        let elsewhere = Arc::clone(&compiled);
        let other = std::thread::spawn(move || applied(&*elsewhere, "<Order><Id>B-2</Id></Order>"))
            .join()
            .expect("the other thread should not panic");
        assert_eq!(
            other.expect("the stylesheet should apply on another thread"),
            "<Invoice><Number>B-2</Number></Invoice>"
        );
        assert!(applied(&*compiled, "<Order>").is_err());
    }

    #[test]
    fn a_stylesheet_let_go_is_let_go_by_the_thread_that_applied_it() {
        let folder = Folder::new("xrust-let-go");
        let place = folder.join("invoice.xsl");
        let first = Xrust
            .compile(STYLESHEET, &place)
            .expect("the stylesheet should compile");
        applied(&*first, "<Order><Id>A-1</Id></Order>").expect("the stylesheet should apply");
        assert_eq!(COMPILED.with_borrow(HashMap::len), 1);
        drop(first);
        let second = Xrust
            .compile(STYLESHEET, &place)
            .expect("the stylesheet should compile");
        applied(&*second, "<Order><Id>B-2</Id></Order>").expect("the stylesheet should apply");
        assert_eq!(
            COMPILED.with_borrow(HashMap::len),
            1,
            "the first stylesheet's compilation should be let go"
        );
    }

    #[test]
    fn a_remote_include_is_refused_without_a_network_attempt() {
        let folder = Folder::new("xrust-remote");
        let place = folder.join("remote.xsl");
        let remote = "<xsl:stylesheet version='1.0' \
xmlns:xsl='http://www.w3.org/1999/XSL/Transform'>\
<xsl:include href='https://example.test/common.xsl'/></xsl:stylesheet>";
        let refused = Xrust
            .compile(remote, &place)
            .err()
            .expect("a remote include should be refused")
            .message;
        assert!(
            refused.contains("fetches nothing over a network"),
            "{refused}"
        );
        // A file that is there, beside the stylesheet's folder and not in it:
        // `file:///` names no file on Windows, which has no root without a
        // drive, and would be refused before the folder is asked.
        let inside = Folder::new("xrust-inside");
        let beside = Folder::new("xrust-beside");
        let common = beside.join("common.xsl");
        std::fs::write(&common, STYLESHEET).expect("the stylesheet should be written beside");
        let outside = Url::from_file_path(&common).expect("a file's path should be a URL");
        let within = inside
            .canonicalize()
            .expect("the folder should have a canonical path");
        let refused = local(&within, &outside)
            .expect_err("a file outside the folder should be refused")
            .to_string();
        assert!(
            refused.contains("outside the stylesheet's folder"),
            "{refused}"
        );
    }
}
