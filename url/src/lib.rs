#![forbid(unsafe_code)]
#![warn(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

//! The addresses `xrust` names documents by, RFC 3986: one read, one joined
//! to the address it is relative to, and a file's path written as one and
//! back. The estate's root puts it in place of the registry's `url`, which
//! `xrust` depends on and which looks host names up over the network, so
//! that an XSLT engine works offline (ADR-0045): there is nothing here to
//! reach a network with.
//!
//! What it is for is comparing and refusing addresses and finding a file
//! beside a stylesheet. A host is kept as it is written, in lower case:
//! nothing here asks what machine it is.

use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use codec::percent;

/// An absolute address: a scheme, and what it says after it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Url(String);

/// Why a text is no address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseError {
    /// It names no scheme, and nothing it could be relative to is given.
    RelativeUrlWithoutBase,
    /// It is relative to an address that has no path, a `mailto:` say.
    RelativeUrlWithCannotBeABaseBase,
    /// It names no file of this system, or the path is not one an address
    /// says: relative, or not Unicode.
    NoFile,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::RelativeUrlWithoutBase => "relative URL without a base",
            Self::RelativeUrlWithCannotBeABaseBase => "relative URL with a base that has no path",
            Self::NoFile => "names no file of this system",
        })
    }
}

impl std::error::Error for ParseError {}

/// An address's components, RFC 3986 appendix B: each as it is written,
/// without the character that marks it.
#[derive(Clone, Copy)]
struct Parts<'a> {
    scheme: Option<&'a str>,
    authority: Option<&'a str>,
    path: &'a str,
    query: Option<&'a str>,
    fragment: Option<&'a str>,
}

impl<'a> Parts<'a> {
    fn of(text: &'a str) -> Self {
        let cut = |text: &'a str, at: char| {
            text.split_once(at)
                .map_or((text, None), |(before, after)| (before, Some(after)))
        };
        let (rest, fragment) = cut(text, '#');
        let (rest, query) = cut(rest, '?');
        let (scheme, rest) = match rest.split_once(':') {
            Some((scheme, after)) if names_a_scheme(scheme) => (Some(scheme), after),
            _ => (None, rest),
        };
        let (authority, path) = rest.strip_prefix("//").map_or((None, rest), |after| {
            let end = after.find('/').unwrap_or(after.len());
            let (authority, path) = after.split_at(end);
            (Some(authority), path)
        });
        Self {
            scheme,
            authority,
            path,
            query,
            fragment,
        }
    }

    /// The address these are, written one way: the scheme and the host in
    /// lower case, `.` and `..` resolved, and what a URI does not carry as
    /// it is as `%XX`.
    fn written(self, scheme: &str) -> Url {
        let plain = |byte: u8| byte.is_ascii_graphic() && !b"\"<>`{}\\^|".contains(&byte);
        let mut url = scheme.to_ascii_lowercase();
        url.push(':');
        if let Some(authority) = self.authority {
            url.push_str("//");
            let (user, host) = authority.rsplit_once('@').unwrap_or(("", authority));
            if user.len() < authority.len() && !user.is_empty() {
                url.push_str(&percent::encode_keeping(user, plain));
                url.push('@');
            }
            let host = host.to_ascii_lowercase();
            url.push_str(&percent::encode_keeping(&host, plain));
        }
        let rooted = self.authority.is_some() || self.path.starts_with('/');
        if rooted {
            let path = resolved(self.path);
            url.push_str(&percent::encode_keeping(&path, plain));
        } else {
            url.push_str(&percent::encode_keeping(self.path, plain));
        }
        for (mark, part) in [('?', self.query), ('#', self.fragment)] {
            if let Some(part) = part {
                url.push(mark);
                url.push_str(&percent::encode_keeping(part, plain));
            }
        }
        Url(url)
    }
}

fn names_a_scheme(text: &str) -> bool {
    text.starts_with(|first: char| first.is_ascii_alphabetic())
        && text
            .chars()
            .all(|next| next.is_ascii_alphanumeric() || "+-.".contains(next))
}

/// A rooted path with its `.` and `..` segments taken, RFC 3986 section
/// 5.2.4; one with nothing in it is the root.
fn resolved(path: &str) -> String {
    let mut kept: Vec<&str> = Vec::new();
    let mut segments = path.strip_prefix('/').unwrap_or(path).split('/').peekable();
    while let Some(segment) = segments.next() {
        let last = segments.peek().is_none();
        match segment {
            "." | "%2e" | "%2E" => {}
            ".." => {
                kept.pop();
            }
            segment => {
                kept.push(segment);
                continue;
            }
        }
        // A path that ends in one of them ends in the folder it is.
        if last {
            kept.push("");
        }
    }
    format!("/{}", kept.join("/"))
}

impl Url {
    /// The address `text` is.
    ///
    /// # Errors
    /// It names no scheme.
    pub fn parse(text: &str) -> Result<Self, ParseError> {
        let text = text.trim_matches(|end: char| end.is_ascii_whitespace());
        let parts = Parts::of(text);
        let scheme = parts.scheme.ok_or(ParseError::RelativeUrlWithoutBase)?;
        Ok(parts.written(scheme))
    }

    /// The address `reference` names from this one, RFC 3986 section 5.2:
    /// itself where it names a scheme.
    ///
    /// # Errors
    /// It is relative and this address has no path to be relative to.
    pub fn join(&self, reference: &str) -> Result<Self, ParseError> {
        let reference = reference.trim_matches(|end: char| end.is_ascii_whitespace());
        let asked = Parts::of(reference);
        if let Some(scheme) = asked.scheme {
            return Ok(asked.written(scheme));
        }
        let base = Parts::of(&self.0);
        let scheme = self.scheme();
        if asked.authority.is_some() {
            return Ok(asked.written(scheme));
        }
        let rooted = base.authority.is_some() || base.path.starts_with('/');
        let within = asked.path.is_empty() && asked.query.is_none();
        if !(rooted || within) {
            return Err(ParseError::RelativeUrlWithCannotBeABaseBase);
        }
        let folder = base
            .path
            .rfind('/')
            .map_or("", |at| base.path.split_at(at).0);
        let merged = format!("{folder}/{}", asked.path);
        let (path, query) = if asked.path.is_empty() {
            (base.path, asked.query.or(base.query))
        } else if asked.path.starts_with('/') {
            (asked.path, asked.query)
        } else {
            (merged.as_str(), asked.query)
        };
        let joined = Parts {
            scheme: None,
            authority: base.authority,
            path,
            query,
            fragment: asked.fragment,
        };
        Ok(joined.written(scheme))
    }

    /// Its scheme, in lower case.
    #[must_use]
    pub fn scheme(&self) -> &str {
        self.0.split_once(':').map_or("", |(scheme, _)| scheme)
    }

    /// It, as it is written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The `file:` address of the absolute path `path`.
    ///
    /// # Errors
    /// The path is relative, or not Unicode.
    pub fn from_file_path(path: impl AsRef<Path>) -> Result<Self, ParseError> {
        let path = path.as_ref();
        let text = path.to_str().ok_or(ParseError::NoFile)?;
        if !path.is_absolute() {
            return Err(ParseError::NoFile);
        }
        Ok(of_path(text, cfg!(windows)))
    }

    /// As [`Url::from_file_path`], of a folder: what is joined to it is in
    /// the folder.
    ///
    /// # Errors
    /// As [`Url::from_file_path`].
    pub fn from_directory_path(path: impl AsRef<Path>) -> Result<Self, ParseError> {
        let Self(mut url) = Self::from_file_path(path)?;
        if !url.ends_with('/') {
            url.push('/');
        }
        Ok(Self(url))
    }

    /// The path of the file it names on this system.
    ///
    /// # Errors
    /// It is no `file:` address, or names no file here: another machine's,
    /// or, on Windows, none on a drive or a share.
    pub fn to_file_path(&self) -> Result<PathBuf, ParseError> {
        self.path_on(cfg!(windows))
            .map(PathBuf::from)
            .ok_or(ParseError::NoFile)
    }

    fn path_on(&self, windows: bool) -> Option<String> {
        let parts = Parts::of(&self.0);
        if self.scheme() != "file" {
            return None;
        }
        let path = percent::decode_strict(parts.path.as_bytes()).ok()?;
        let path = String::from_utf8(path).ok()?;
        if path.contains('\0') {
            return None;
        }
        let host = parts.authority.filter(|host| *host != "localhost");
        let host = host.unwrap_or_default();
        if !windows {
            return host.is_empty().then_some(path);
        }
        let path = path.replace('/', "\\");
        if !host.is_empty() {
            return Some(format!("\\\\{host}{path}"));
        }
        let mut named = path.strip_prefix('\\')?.chars();
        let drive = named
            .next()
            .is_some_and(|drive| drive.is_ascii_alphabetic());
        (drive && named.next() == Some(':') && named.next() == Some('\\'))
            .then(|| path.split_at(1).1.to_string())
    }
}

/// The address of the absolute path `text`, as Windows writes a path or as
/// every other system does.
fn of_path(text: &str, windows: bool) -> Url {
    let written = |authority, path: &str| {
        // What a path holds is a name, never an escape, a query or a
        // fragment.
        let path = percent::encode_keeping(path, |byte| {
            byte.is_ascii_graphic() && !b"%?#".contains(&byte)
        });
        Parts {
            scheme: None,
            authority: Some(authority),
            path: &path,
            query: None,
            fragment: None,
        }
        .written("file")
    };
    if !windows {
        return written("", text);
    }
    let text = text.replace('\\', "/");
    let share = text.strip_prefix("//?/UNC/").or_else(|| {
        text.strip_prefix("//")
            .filter(|rest| !rest.starts_with("?/"))
    });
    if let Some(share) = share {
        let end = share.find('/').unwrap_or(share.len());
        let (host, path) = share.split_at(end);
        return written(host, path);
    }
    written(
        "",
        &format!("/{}", text.strip_prefix("//?/").unwrap_or(&text)),
    )
}

impl fmt::Display for Url {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for Url {
    type Err = ParseError;

    fn from_str(text: &str) -> Result<Self, ParseError> {
        Self::parse(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reference_is_resolved_as_rfc_3986_section_5_4_resolves_it() {
        let base = Url::parse("HTTP://a/b/c/d;p?q").expect("an address");
        for (reference, resolved) in [
            ("g:h", "g:h"),
            ("g", "http://a/b/c/g"),
            ("./g", "http://a/b/c/g"),
            ("g/", "http://a/b/c/g/"),
            ("/g", "http://a/g"),
            ("//G", "http://g/"),
            ("?y", "http://a/b/c/d;p?y"),
            ("g?y#s", "http://a/b/c/g?y#s"),
            ("#s", "http://a/b/c/d;p?q#s"),
            ("", "http://a/b/c/d;p?q"),
            (".", "http://a/b/c/"),
            ("..", "http://a/b/"),
            ("../../g", "http://a/g"),
            ("../../../../g", "http://a/g"),
            ("g;x=1/../y", "http://a/b/c/y"),
            ("a b", "http://a/b/c/a%20b"),
        ] {
            let joined = base.join(reference).expect("joins");
            assert_eq!(joined.as_str(), resolved, "{reference}");
        }
    }

    #[test]
    fn what_is_no_address_is_refused() {
        for text in ["", "common.xsl", "/common.xsl", "1a:b", "//host/x"] {
            let refused = Url::parse(text).expect_err("names no scheme");
            assert_eq!(refused, ParseError::RelativeUrlWithoutBase, "{text}");
        }
        let mail = Url::parse("mailto:a@example.org").expect("an address");
        assert_eq!(mail.scheme(), "mailto");
        assert_eq!(
            mail.join("x"),
            Err(ParseError::RelativeUrlWithCannotBeABaseBase)
        );
        assert_eq!(mail.to_file_path(), Err(ParseError::NoFile));
    }

    #[test]
    fn a_files_path_is_an_address_and_back() {
        for (path, address, windows) in [
            (
                "/srv/my maps/50%#1?.xsl",
                "file:///srv/my%20maps/50%25%231%3F.xsl",
                false,
            ),
            ("C:\\Maps\\a b.xsl", "file:///C:/Maps/a%20b.xsl", true),
            ("\\\\host\\maps\\a.xsl", "file://host/maps/a.xsl", true),
        ] {
            let url = of_path(path, windows);
            assert_eq!(url.as_str(), address);
            assert_eq!(url.path_on(windows).as_deref(), Some(path));
        }
        let verbatim = |path| of_path(path, true).0;
        assert_eq!(verbatim("\\\\?\\C:\\Maps"), "file:///C:/Maps");
        assert_eq!(verbatim("\\\\?\\UNC\\host\\maps"), "file://host/maps");
        for (address, windows) in [
            ("file://elsewhere/etc/x", false),
            ("file:///etc/x", true),
            ("file:///a%00b", false),
            ("file:///a%zz", false),
            ("https://example.org/x", false),
        ] {
            let url = Url::parse(address).expect("an address");
            assert_eq!(url.path_on(windows), None, "{address}");
        }
        assert_eq!(Url::from_file_path("beside.xsl"), Err(ParseError::NoFile));
    }

    #[test]
    fn what_climbs_out_of_a_folder_by_an_escape_is_read_as_it_climbs() {
        let base = of_path("/srv/maps/", false);
        let climbed = base.join("a/..%2F..%2Fsecret").expect("joins");
        let path = climbed.path_on(false).expect("a path");
        assert_eq!(path, "/srv/maps/a/../../secret", "its reader canonicalizes");
    }
}
