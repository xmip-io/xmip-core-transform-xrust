# xmip-core-transform-xrust

The xrust XSLT (Extensible Stylesheet Language Transformations) engine, a
technology of
[xmip-core-transform](https://github.com/xmip-io/xmip-core-transform):
an engine the Stylesheet unit could choose by a step's `engine = "xrust"`.
`xrust` (Apache-2.0) implements XSLT 1.0 over the XQuery and XPath Data Model 3.1, so a
step needing a later version through it is refused when it is opened. Its
trees are built on `Rc`: a stylesheet is compiled when its step is opened and
once more on each thread that applies it, never per Message.

Offline (ADR-0045, amendment 2026-10-22): `xrust` reads nothing itself and
asks for every document an `xsl:include`, `xsl:import` or `document()`
names; this engine answers from the stylesheet's own folder and below
alone, and refuses `http:`, `https:` and every other address in words,
before anything is read.

## Linked by nothing

Mounted inside the transform capability and a member of the estate's one
workspace (the owner, 2026-11-28: *Mount the rest, they should have code*),
and no unit and no node build links it. `xrust` depends on `url`, not
optionally, and `url`'s `Url::socket_addrs` looks a host name up through the
standard library's `ToSocketAddrs`, which `test/Offline.Test.ps1` refuses in
anything the standard units compile (open problem 53). It reads XML (Extensible Markup Language) with
`xrust`'s own parser, not the estate's one reader in xmip-core-library-codec
(open problem 237). Until both are answered the Stylesheet unit has no
engine, and a step naming one is refused when it is opened.

## Build and test

```powershell
cargo test --package xmip-core-transform-xrust
```

It builds only inside the estate (ADR-0016, amendment 2026-11-27).
