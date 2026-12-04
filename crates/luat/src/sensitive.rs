// Copyright 2019-2026 Maravilla Labs, operated by SOLUTAS GmbH, Switzerland
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

//! Render-time handling of sensitive content.
//!
//! Templates mark content as sensitive with `{!if cond}...{/if}` blocks and
//! `{!expr}` values. By default these render like `{#if}` blocks and `{expr}`
//! values (a sensitive block is preceded by a `<!-- sensitive -->` comment).
//!
//! An embedding application can install a [`SensitiveHandler`] with
//! [`Engine::set_sensitive_handler`](crate::Engine::set_sensitive_handler).
//! From then on, sensitive blocks are not evaluated. Every branch is rendered
//! to a string and handed to the handler together with the condition's source
//! text, and whatever string the handler returns is written to the output
//! as is (not escaped). A `{!expr}` value is likewise replaced by whatever
//! the handler returns for the expression's source text.
//!
//! The choice is made at render time, so precompiled bundles behave the same
//! as templates compiled in process.

use crate::error::Result;

/// A sensitive `{!if}` block, with every branch already rendered.
#[derive(Debug, Clone, Copy)]
pub struct SensitiveBranch<'a> {
    /// Source text of the condition.
    pub condition: &'a str,
    /// The rendered `then` branch.
    pub then_html: &'a str,
    /// The rendered `else` branch, or `None` when the block has none.
    ///
    /// For an `{:else if}` chain this is the output of the nested block,
    /// which the handler has already been called for.
    pub else_html: Option<&'a str>,
    /// Line of the condition in the template source (1-indexed).
    pub line: usize,
}

/// A sensitive `{!expr}` value.
#[derive(Debug, Clone, Copy)]
pub struct SensitiveValue<'a> {
    /// Source text of the expression.
    pub expression: &'a str,
    /// Line of the expression in the template source (1-indexed).
    pub line: usize,
}

/// A sensitive `{!each}` block. The list is not evaluated: the body is
/// rendered once, as a pattern, with the item and index variables unbound.
///
/// Inside such a body, item data must be written as sensitive values and
/// conditions (`{!item.name}`, `{!if item.flag}`), which reach the handler
/// as text. A plain `{item.name}` is evaluated while the pattern renders,
/// when `item` is nil, and fails.
#[derive(Debug, Clone, Copy)]
pub struct SensitiveEach<'a> {
    /// Source text of the list expression.
    pub list: &'a str,
    /// Name of the item variable.
    pub item: &'a str,
    /// Name of the index variable, if the block declares one.
    pub index: Option<&'a str>,
    /// The body, rendered once. Sensitive content inside it has already
    /// been handled.
    pub body_html: &'a str,
    /// The rendered `{:empty}` branch, if the block has one.
    pub empty_html: Option<&'a str>,
    /// Line of the list expression in the template source (1-indexed).
    pub line: usize,
}

/// Decides what is written for sensitive content.
///
/// The returned strings are written to the output unescaped. Returning an
/// error aborts the render.
///
/// On native builds, implementations must be thread-safe (`Send + Sync`).
#[cfg(not(target_arch = "wasm32"))]
pub trait SensitiveHandler: Send + Sync {
    /// Returns the output for a sensitive `{!if}` block.
    fn branch(&self, block: SensitiveBranch<'_>) -> Result<String>;

    /// Returns the output for a sensitive `{!each}` block.
    fn each(&self, block: SensitiveEach<'_>) -> Result<String>;

    /// Returns the output for a sensitive `{!expr}` value.
    fn value(&self, hole: SensitiveValue<'_>) -> Result<String>;
}

/// Decides what is written for sensitive content (WASM variant).
#[cfg(target_arch = "wasm32")]
pub trait SensitiveHandler {
    /// Returns the output for a sensitive `{!if}` block.
    fn branch(&self, block: SensitiveBranch<'_>) -> Result<String>;

    /// Returns the output for a sensitive `{!each}` block.
    fn each(&self, block: SensitiveEach<'_>) -> Result<String>;

    /// Returns the output for a sensitive `{!expr}` value.
    fn value(&self, hole: SensitiveValue<'_>) -> Result<String>;
}
