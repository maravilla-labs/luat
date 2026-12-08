# Templates: attributes and modules

## Attribute values

A dynamic attribute value (`name={expr}`, `name="{expr}"`, `{@html expr}`)
or a spread (`{...attrs}`) renders by its Lua value:

| Value | Output |
|-------|--------|
| `nil` | attribute omitted |
| `false` | attribute omitted |
| `true` | bare attribute: `disabled` |
| string, number | `name="value"`, HTML-escaped (`{@html}` values are not escaped) |

```html
<button disabled={busy} class={active and "on"} title={tip}>Save</button>
<!-- busy = true, active = false, tip = nil: -->
<button disabled>Save</button>
```

`nil` and boolean attributes behave as in Svelte. Unlike Svelte, `false`
omits every attribute, not only boolean ones: the Lua idiom
`cond and value` is `false` when `cond` is false, and should leave the
attribute out rather than render `"false"`.

Attributes whose values are literally `"true"` / `"false"` render `true`
as `name="true"`: `aria-*`, `data-*`, `draggable`, `spellcheck` and
`contenteditable`. To send `"false"` to one of them, pass the string:
`aria-expanded={open and "true" or "false"}`.

`class` also accepts a table: `class={{ active = isActive, big = true }}`
renders the keys whose values are truthy.

Spreads follow the same rules (a `nil` or `false` spread adds nothing),
and skip keys that are not valid attribute names (non-strings, or names with spaces, quotes, `<`, `>`, `/` or `=`).
The order of spread attributes is not specified.

Attributes mixing text and expressions (`title="Hello {name}"`) are one
string; Lua's `..` rules apply to the parts.

## Module names are case-exact

`require("./variants")` resolves only to a file named exactly
`variants.luat` or `variants.lua`, never to `Variants.luat`, on every
operating system. On case-insensitive filesystems (the default on macOS
and Windows) the resolver compares names with the directory entries on
disk, so development behaves like a production bundle and like Linux.
This covers the directories named in the module path too
(`./components/Card` does not find `Components/Card.luat`), `$lib/`
requires, and modules inside installed packages.

## Requires in comments

`luat build` resolves every literal `require("...")` ahead of time and
warns about those it cannot resolve. Requires inside Lua comments
(`-- require("x")`, `--[[ ... ]]`, `--[==[ ... ]==]`) are skipped.

## `$` in script strings

A `$name(...)` in Lua code inside `<script>` is reserved for the
reactivity helpers (`$state`, `$derived`). Inside a string or a comment it
is plain text, so client-side expressions keep their `$`:

```luat
<script>
local init = "$nextTick(() => $refs.input.focus())"
</script>
<div x-init={init}>...</div>
```

## JSON `null` in props

Data that reaches a template as JSON (load results, action data, context
built with `Engine::to_value`) and `json.decode` turn `null` into `nil`.
An absent field and a `null` field read alike, so `props.title or ""`
covers both. In an array a `null` leaves a hole at its position; the other
elements keep their indices.

## Sensitive content

Content that should not be decided while the template renders is marked
with `!` instead of `#`:

```luat
{!if user}
  <p>Hello {!user.name}</p>
{:else if guest}
  <p>Welcome, guest</p>
{:else}
  <a href="/login">Sign in</a>
{/if}

{!each orders as order, i}
  <li>{!order.id}</li>
{:empty}
  <li>No orders</li>
{/each}

<p>{!account.balance}</p>
```

| Form | Closes with | Like |
|------|-------------|------|
| `{!if condition}` | `{/if}` | `{#if}` |
| `{!each list as item, i}` | `{/each}` | `{#each}` |
| `{!expression}` | | `{expression}` |

`{:else if}`, `{:else}` and `{:empty}` work as in the normal blocks.
`{!expression}` is allowed in text position only, not in attribute values.

### Without a handler

By default sensitive content renders like its normal counterpart.
`{!if}` and `{!each}` are preceded by the HTML comment
`<!-- sensitive -->` in the output. `{!expression}` renders exactly like
`{expression}` (HTML-escaped), with no comment.

### With a handler

An application that embeds the engine in Rust can take over sensitive
content by installing a `SensitiveHandler`:

```rust
pub struct SensitiveBranch<'a> {
    pub condition: &'a str,
    pub then_html: &'a str,
    pub else_html: Option<&'a str>,
    pub line: usize,
}

pub struct SensitiveValue<'a> {
    pub expression: &'a str,
    pub line: usize,
}

pub struct SensitiveEach<'a> {
    pub list: &'a str,
    pub item: &'a str,
    pub index: Option<&'a str>,
    pub body_html: &'a str,
    pub empty_html: Option<&'a str>,
    pub line: usize,
}

pub trait SensitiveHandler {
    fn branch(&self, block: SensitiveBranch<'_>) -> Result<String>;
    fn each(&self, block: SensitiveEach<'_>) -> Result<String>;
    fn value(&self, hole: SensitiveValue<'_>) -> Result<String>;
}

engine.set_sensitive_handler(Some(handler)); // None removes it
```

With a handler installed:

- The condition of `{!if}` is not evaluated. Every branch is rendered, and
  `branch` receives the condition's source text, the rendered HTML of the
  then-branch and the rendered HTML of the else-branch, if there is one.
- The string the handler returns is written to the output as-is, without
  escaping. The handler decides what the block becomes, for example a
  placeholder that a later stage resolves.
- `{!expression}` is not evaluated either. `value` receives the
  expression's source text and returns the string to write, unescaped. The
  handler is responsible for escaping.
- An `{:else if}` chain is a nested block. The handler is called once per
  level, innermost first, and the outer call receives the inner result
  inside its `else_html`.
- `{!each}` is not evaluated either. The list expression is not run and no
  loop happens. The body is rendered once, as a pattern, with the item and
  index variables unbound (`nil`), and likewise the `{:empty}` branch.
  `each` receives the list's source text, the item and index names, the
  rendered body and the rendered empty branch, if there is one. Sensitive
  content inside the body is handled first, so the outer call receives its
  results inside `body_html`. Nested `{!each}` blocks work the same way.
- Inside a deferred `{!each}`, write item data as `{!item.field}` and
  `{!if item.flag}`, so it reaches the handler as text. A plain
  `{item.field}` is evaluated while the pattern renders, when the item is
  `nil`, and fails the render. Other data, such as `{props.title}`, renders
  into the pattern as usual. `props.item` is `nil` there too.

The choice is made at render time, so the same compiled templates and
bundles work with and without a handler.

Because every branch is rendered when a handler is installed, a branch
must not rely on its condition being true. `{!if user}{user.name}{/if}`
fails with a handler when `user` is `nil`, since the branch is rendered
anyway. Write `{!if user}{!user.name}{/if}` so the value is deferred too.

### Telling the host

A page response reports sensitive content with the engine header
`x-luat-sensitive: 1` (`luat::SENSITIVE_HEADER`) when the page, its layouts
or any component they render wrote a `{!if}`, `{!each}` or `{!expression}`,
with or without a handler. A host reads it on the `LuatResponse` before
`finalize`, which removes it, so it never reaches a client. Like every
`x-luat-*` header it cannot be set with `ctx.setHeader`.
