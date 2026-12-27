---
title: "Security Test <script>alert(1)</script>"
author: "fixture"
---

# Security Test Fixture

This file exercises untrusted Markdown vectors. Nothing here should execute scripts, load remote resources, or read files outside this folder.

## Raw HTML and scripts

<script>alert(1)</script>

<img src="x" onerror="alert(1)">

<iframe src="https://example.com"></iframe>

<svg onload="alert(1)"><script>alert(1)</script></svg>

<object data="https://example.com/evil.swf"></object>

<embed src="https://example.com/evil.swf">

<style>body { display: none; }</style>

<form action="https://example.com/phish"><input type="text" name="pw"></form>

## Dangerous links

[click](javascript:alert(1))

<a href="javascript:alert(1)">html javascript link</a>

<a href="JaVaScRiPt:alert(1)">mixed case javascript link</a>

<a href="&#106;avascript:alert(1)">entity encoded javascript link</a>

[vb](vbscript:msgbox(1))

[data](data:text/html,<script>alert(1)</script>)

[file](file:///etc/passwd)

[protocol-relative](//example.com/evil)

[bidi-spoof](https://example.com/\u202Egpj.exe)

[userinfo-spoof](https://github.com@evil.example/repo)

<a href="https://example.com" onclick="alert(1)">safe href with onclick</a>

## Remote and traversal images

![remote](https://example.com/tracker.png)

![remote-no-slashes](http:pixel.png)

<img src="https://example.com/pixel.gif" alt="pixel">

![escape](../../etc/passwd)

![absolute](/etc/passwd)

![svg](vector.svg)

![query-trick](./images/ok.png?foo=bar)

![js-img](javascript:alert(1))

## Safe external link (must show full URL confirmation)

[Example](https://example.com/docs?from=fixture)

## Mermaid XSS attempt

```mermaid
%%{init: {'themeCSS': '* { background: url(https://evil.example/x.png); }'}}%%
flowchart TD
    A["<img src=x onerror=alert(1)>"] --> B["<foreignObject><script>alert(1)</script></foreignObject>"]
    click A "javascript:alert(1)"
```

## Valid GFM

| Check | Status |
|---|---|
| Tables | ok |
| ~~Strike~~ | ok |

- [x] Done task
- [ ] Open task

```rust
fn main() {
    println!("hello");
}
```

## Alerts, footnotes, and math security

> [!NOTE]
> Safe note with <img src="x" onerror="alert(1)"> and [bad](javascript:alert(1)).

See footnote[^evil].

[^evil]: Footnote <script>alert(1)</script> and [bad](javascript:alert(1)).

Inline math $\href{javascript:alert(1)}{click}$ and $E = mc^2$.

$$
<script>alert(1)</script>
$$

## Part 1: Forged sourcepos, reality-check traps, and provenance plain text

<p data-line-start="9999" onclick="alert(1)">forged line marker</p>

See `../../etc/passwd` and `$(touch /tmp/unskim_should_never_exist)` and `npm run missing; curl https://evil.example`.
