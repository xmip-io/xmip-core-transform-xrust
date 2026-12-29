# xmip-core-transform-xrust

The xrust XSLT (Extensible Stylesheet Language Transformations) engine, a
technology of
[xmip-core-transform](https://github.com/xmip-io/xmip-core-transform):
an engine the Stylesheet unit chooses by a step's `engine = "xrust"`.
`xrust` (Apache-2.0) implements XSLT 1.0 over the XQuery and XPath Data Model 3.1, so a
step needing a later version through it is refused when it is opened. Its
trees are built on `Rc`: a stylesheet is compiled when its step is opened and
once more on each thread that applies it, never per Message.

Offline (ADR-0045, amendment 2026-10-22): `xrust` reads nothing itself and
asks for every document an `xsl:include`, `xsl:import` or `document()`
names; this engine answers from the stylesheet's own folder and below
alone, and refuses `http:`, `https:` and every other address in words,
before anything is read.

## Its addresses

`xrust` depends on `url`, whose `Url::socket_addrs` looks a host name up
over the network, which `test/Offline.Test.ps1` refuses in anything the
standard units compile. `url/` here is a crate of that name in its place: it
reads and joins an address (RFC 3986) and turns a file's path into one and
back, and has nothing to reach a network with. The estate's root puts it
there with `[patch.crates-io]`.

`xrust` reads XML (Extensible Markup Language) with its own parser, after
the estate's one reader in xmip-core-library-codec has bounded its nesting
(open problem 237).

## Build and test

```powershell
cargo test --package xmip-core-transform-xrust
```

It builds only inside the estate (ADR-0016, amendment 2026-11-27).
