// Copyright 2019-2026 Maravilla Labs, operated by SOLUTAS GmbH, Switzerland
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

//! Sensitive content: `{!if}` blocks and `{!expr}` values render inline
//! unless the engine has a sensitive handler, which then decides the output.

#![allow(clippy::result_large_err)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use luat::memory_resolver::MemoryResourceResolver;
use luat::{
    Engine, LuatError, LuatRequest, LuatResponse, Result, Router, SensitiveBranch, SensitiveEach,
    SensitiveHandler, SensitiveValue,
};

#[derive(Debug, Clone, PartialEq)]
enum Call {
    Branch {
        condition: String,
        then_html: String,
        else_html: Option<String>,
        line: usize,
    },
    Value {
        expression: String,
        line: usize,
    },
    Each {
        list: String,
        item: String,
        index: Option<String>,
        body_html: String,
        empty_html: Option<String>,
        line: usize,
    },
}

/// Records every call and answers with fixed markup.
#[derive(Default)]
struct Recorder {
    calls: Mutex<Vec<Call>>,
}

impl Recorder {
    fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }
}

impl SensitiveHandler for Recorder {
    fn branch(&self, block: SensitiveBranch<'_>) -> Result<String> {
        self.calls.lock().unwrap().push(Call::Branch {
            condition: block.condition.to_string(),
            then_html: block.then_html.to_string(),
            else_html: block.else_html.map(str::to_string),
            line: block.line,
        });
        Ok(format!("<b>[{}]</b>", block.condition.len()))
    }

    fn each(&self, block: SensitiveEach<'_>) -> Result<String> {
        self.calls.lock().unwrap().push(Call::Each {
            list: block.list.to_string(),
            item: block.item.to_string(),
            index: block.index.map(str::to_string),
            body_html: block.body_html.to_string(),
            empty_html: block.empty_html.map(str::to_string),
            line: block.line,
        });
        Ok(format!("<ol>[{}]</ol>", block.list.len()))
    }

    fn value(&self, hole: SensitiveValue<'_>) -> Result<String> {
        self.calls.lock().unwrap().push(Call::Value {
            expression: hole.expression.to_string(),
            line: hole.line,
        });
        Ok("<u>hole</u>".to_string())
    }
}

struct Failing;

impl SensitiveHandler for Failing {
    fn branch(&self, _: SensitiveBranch<'_>) -> Result<String> {
        Err(LuatError::InvalidTemplate("handler refused".to_string()))
    }
    fn each(&self, _: SensitiveEach<'_>) -> Result<String> {
        Err(LuatError::InvalidTemplate("handler refused".to_string()))
    }
    fn value(&self, _: SensitiveValue<'_>) -> Result<String> {
        Err(LuatError::InvalidTemplate("handler refused".to_string()))
    }
}

fn engine() -> Engine<MemoryResourceResolver> {
    Engine::with_memory_cache(MemoryResourceResolver::new(), 8).unwrap()
}

fn install(engine: &Engine<MemoryResourceResolver>) -> Arc<Recorder> {
    let recorder = Arc::new(Recorder::default());
    engine.set_sensitive_handler(Some(recorder.clone())).unwrap();
    recorder
}

/// Renders with `t`, `u` booleans, `x` = "<i>" and `items` = a, b.
fn render_with(engine: &Engine<MemoryResourceResolver>, template: &str, t: bool, u: bool) -> Result<String> {
    let lua = engine.lua();
    let mut ctx = HashMap::new();
    ctx.insert("t".to_string(), mlua::Value::Boolean(t));
    ctx.insert("u".to_string(), mlua::Value::Boolean(u));
    ctx.insert("x".to_string(), mlua::Value::String(lua.create_string("<i>").unwrap()));
    ctx.insert(
        "items".to_string(),
        mlua::Value::Table(lua.create_sequence_from(vec!["a", "b"]).unwrap()),
    );
    engine.render_source(template, &ctx)
}

fn render(template: &str, t: bool, u: bool) -> String {
    render_with(&engine(), template, t, u).unwrap()
}

// (a) Without a handler, the output is what it was before the handler existed.

#[test]
fn inline_if_matches_the_previous_output() {
    let tpl = "<p>{!if props.t}<b>yes</b>{/if}</p>";
    assert_eq!(render(tpl, true, false), "<p><!-- sensitive --><b>yes</b></p>");
    assert_eq!(render(tpl, false, false), "<p><!-- sensitive --></p>");
}

#[test]
fn inline_if_else_matches_the_previous_output() {
    let tpl = "<p>{!if props.t}<b>yes</b>{:else}<i>no</i>{/if}</p>";
    assert_eq!(render(tpl, true, true), "<p><!-- sensitive --><b>yes</b></p>");
    assert_eq!(render(tpl, false, true), "<p><!-- sensitive --><i>no</i></p>");
}

#[test]
fn inline_else_if_chain_repeats_the_comment_per_level() {
    let tpl = "<p>{!if props.t}A{:else if props.u}B{:else}C{/if}</p>";
    assert_eq!(render(tpl, true, true), "<p><!-- sensitive -->A</p>");
    assert_eq!(render(tpl, false, true), "<p><!-- sensitive --><!-- sensitive -->B</p>");
    assert_eq!(render(tpl, false, false), "<p><!-- sensitive --><!-- sensitive -->C</p>");

    let no_else = "<p>{!if props.t}A{:else if props.u}B{/if}</p>";
    assert_eq!(render(no_else, false, false), "<p><!-- sensitive --><!-- sensitive --></p>");
}

#[test]
fn inline_nested_blocks_match_the_previous_output() {
    let tpl = "<p>{!if props.t}{!if props.u}in{:else}out{/if}{/if}</p>";
    assert_eq!(render(tpl, true, true), "<p><!-- sensitive --><!-- sensitive -->in</p>");
    assert_eq!(render(tpl, true, false), "<p><!-- sensitive --><!-- sensitive -->out</p>");
    assert_eq!(render(tpl, false, true), "<p><!-- sensitive --></p>");
}

#[test]
fn inline_each_matches_the_previous_output() {
    let tpl = "{!each props.items as item}<i>{item}</i>{/each}";
    assert_eq!(render(tpl, true, true), "<!-- sensitive --><i>a</i><i>b</i>");
}

#[test]
fn inline_local_stays_scoped_to_its_branch() {
    let tpl = "{!if props.t}{@local z = 5}<b>{z}</b>{/if}";
    assert_eq!(render(tpl, true, true), "<!-- sensitive --><b>5</b>");
    assert_eq!(render(tpl, false, true), "<!-- sensitive -->");
}

#[test]
fn inline_if_inside_each_sees_the_loop_variables() {
    let tpl = "<ul>{#each props.items as item, i}<li>{!if props.t}{item}{i}{:else}-{/if}</li>{/each}</ul>";
    assert_eq!(
        render(tpl, true, true),
        "<ul><li><!-- sensitive -->a1</li><li><!-- sensitive -->b2</li></ul>"
    );
    assert_eq!(
        render(tpl, false, true),
        "<ul><li><!-- sensitive -->-</li><li><!-- sensitive -->-</li></ul>"
    );
}

// (b) The handler gets the condition, both rendered branches and the line;
// its answer is written unescaped.

#[test]
fn handler_receives_the_block_and_its_answer_is_written_raw() {
    let engine = engine();
    let recorder = install(&engine);
    let tpl = "<div>\n  {!if props.t}\n    <b>{props.x}</b>\n  {:else}\n    <i>none</i>\n  {/if}\n</div>";
    let out = render_with(&engine, tpl, false, false).unwrap();
    assert_eq!(out, "<div><b>[7]</b></div>");
    assert_eq!(
        recorder.calls(),
        [Call::Branch {
            condition: "props.t".to_string(),
            then_html: "<b>&lt;i&gt;</b>".to_string(),
            else_html: Some("<i>none</i>".to_string()),
            line: 2,
        }]
    );
}

#[test]
fn else_is_none_when_the_block_has_no_else() {
    let engine = engine();
    let recorder = install(&engine);
    render_with(&engine, "{!if props.t}A{/if}", true, true).unwrap();
    assert_eq!(
        recorder.calls(),
        [Call::Branch {
            condition: "props.t".to_string(),
            then_html: "A".to_string(),
            else_html: None,
            line: 1,
        }]
    );
}

#[test]
fn else_if_chain_calls_the_handler_per_level_innermost_first() {
    let engine = engine();
    let recorder = install(&engine);
    let out = render_with(&engine, "{!if props.t}A{:else if props.u}B{:else}C{/if}", true, true).unwrap();
    // The inner handler call's answer is the outer block's else branch.
    assert_eq!(out, "<b>[7]</b>");
    let calls = recorder.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0],
        Call::Branch {
            condition: "props.u".to_string(),
            then_html: "B".to_string(),
            else_html: Some("C".to_string()),
            line: 1,
        }
    );
    assert_eq!(
        calls[1],
        Call::Branch {
            condition: "props.t".to_string(),
            then_html: "A".to_string(),
            else_html: Some("<b>[7]</b>".to_string()),
            line: 1,
        }
    );
}

// (c) With a handler the condition is not evaluated.

#[test]
fn condition_is_not_evaluated_with_a_handler() {
    let tpl = "{!if props.missing.deeper}A{:else}B{/if}";
    assert!(render_with(&engine(), tpl, true, true).is_err(), "evaluated inline without a handler");

    let engine = engine();
    let recorder = install(&engine);
    assert_eq!(render_with(&engine, tpl, true, true).unwrap(), "<b>[20]</b>");
    assert_eq!(recorder.calls().len(), 1);
}

// (d) Nesting, components, loops, layouts, bundles.

#[test]
fn nested_blocks_are_handled_inner_first() {
    let engine = engine();
    let recorder = install(&engine);
    let out = render_with(&engine, "{!if props.t}[{!if props.u}in{/if}]{/if}", true, true).unwrap();
    assert_eq!(out, "<b>[7]</b>");
    assert_eq!(
        recorder.calls(),
        [
            Call::Branch {
                condition: "props.u".to_string(),
                then_html: "in".to_string(),
                else_html: None,
                line: 1,
            },
            Call::Branch {
                condition: "props.t".to_string(),
                then_html: "[<b>[7]</b>]".to_string(),
                else_html: None,
                line: 1,
            },
        ]
    );
}

#[test]
fn block_inside_component_children() {
    let resolver = MemoryResourceResolver::new();
    resolver.add_template("Card.luat", "<section>{@render props.children?.()}</section>".to_string());
    let engine = Engine::with_memory_cache(resolver, 8).unwrap();
    let recorder = install(&engine);
    let tpl = "<script>\n  local Card = require(\"Card.luat\")\n</script>\n<Card><p>{!if props.t}secret {props.x}{:else}public{/if}</p></Card>";
    let out = render_with(&engine, tpl, true, true).unwrap();
    assert_eq!(out, "<section><p><b>[7]</b></p></section>");
    assert_eq!(
        recorder.calls(),
        [Call::Branch {
            condition: "props.t".to_string(),
            then_html: "secret &lt;i&gt;".to_string(),
            else_html: Some("public".to_string()),
            line: 4,
        }]
    );
}

#[test]
fn block_inside_a_component_template_sees_the_handler() {
    let resolver = MemoryResourceResolver::new();
    resolver.add_template("Gate.luat", "<div>{!if props.open}inside{/if}</div>".to_string());
    let engine = Engine::with_memory_cache(resolver, 8).unwrap();
    let recorder = install(&engine);
    let tpl = "<script>\n  local Gate = require(\"Gate.luat\")\n</script>\n<Gate open={props.t} />";
    assert_eq!(render_with(&engine, tpl, true, true).unwrap(), "<div><b>[10]</b></div>");
    assert_eq!(recorder.calls().len(), 1);
}

#[test]
fn block_inside_each_uses_the_loop_item() {
    let engine = engine();
    let recorder = install(&engine);
    let tpl = "{#each props.items as item, i}{!if props.t}{item}{i}{:else}-{/if}{/each}";
    let out = render_with(&engine, tpl, true, true).unwrap();
    assert_eq!(out, "<b>[7]</b><b>[7]</b>");
    let thens: Vec<_> = recorder
        .calls()
        .into_iter()
        .map(|c| match c {
            Call::Branch { then_html, .. } => then_html,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(thens, ["a1", "b2"]);
}

#[test]
fn local_inside_a_branch_stays_in_that_branch() {
    let engine = engine();
    let recorder = install(&engine);
    let tpl = "{!if props.t}{@local z = 5}<b>{z}</b>{:else}{@local z = 6}<i>{z}</i>{/if}";
    render_with(&engine, tpl, true, true).unwrap();
    assert_eq!(
        recorder.calls(),
        [Call::Branch {
            condition: "props.t".to_string(),
            then_html: "<b>5</b>".to_string(),
            else_html: Some("<i>6</i>".to_string()),
            line: 1,
        }]
    );
}

fn app(files: &[(&str, &str)]) -> (Engine<MemoryResourceResolver>, Router) {
    let resolver = MemoryResourceResolver::new();
    for (path, source) in files {
        resolver.add_template(path, source.to_string());
    }
    let engine = Engine::with_memory_cache(resolver, 32).unwrap();
    let router = Router::from_paths(files.iter().map(|(p, _)| *p));
    (engine, router)
}

fn body(engine: &Engine<MemoryResourceResolver>, router: &Router, path: &str) -> String {
    let route = router.match_url(path).expect("route");
    match engine.respond(&route, &LuatRequest::new(path, "GET")).unwrap() {
        LuatResponse::Html { body, .. } => body,
        other => panic!("expected html, got {other:?}"),
    }
}

#[test]
fn page_and_layout_both_see_the_handler() {
    let (engine, router) = app(&[
        ("+layout.luat", "<main>{!if props.layoutFlag}L{/if}|{@html props.children}</main>"),
        ("+page.luat", "<p>{!if props.pageFlag}P{:else}Q{/if} {!props.name}</p>"),
        (
            "+page.server.lua",
            "function load() return { pageFlag = true, layoutFlag = true, name = '<n>' } end",
        ),
    ]);

    assert_eq!(
        body(&engine, &router, "/"),
        "<main><!-- sensitive -->L|<p><!-- sensitive -->P &lt;n&gt;</p></main>"
    );

    let recorder = install(&engine);
    assert_eq!(
        body(&engine, &router, "/"),
        "<main><b>[16]</b>|<p><b>[14]</b> <u>hole</u></p></main>"
    );
    let calls = recorder.calls();
    // The page renders first, then the layout around it.
    assert_eq!(
        calls,
        [
            Call::Branch {
                condition: "props.pageFlag".to_string(),
                then_html: "P".to_string(),
                else_html: Some("Q".to_string()),
                line: 1,
            },
            Call::Value { expression: "props.name".to_string(), line: 1 },
            Call::Branch {
                condition: "props.layoutFlag".to_string(),
                then_html: "L".to_string(),
                else_html: None,
                line: 1,
            },
        ]
    );
}

#[cfg(feature = "filesystem")]
#[test]
fn handler_applies_to_a_precompiled_bundle() {
    use luat::bundle::{build, BuildOptions};
    use luat::{App, Bundle};

    let dir = tempfile::tempdir().unwrap();
    let routes = dir.path().join("routes");
    std::fs::create_dir_all(&routes).unwrap();
    std::fs::write(routes.join("+page.luat"), "<p>{!if props.secret}shown{:else}hidden{/if}</p>").unwrap();
    std::fs::write(routes.join("+page.server.lua"), "function load() return { secret = false } end").unwrap();
    let options = BuildOptions {
        routes_dir: routes,
        lib_dir: None,
        app_html: None,
        module_dirs: vec![],
        host_modules: vec![],
        packages_dir: None,
        assets: None,
    };
    let source = build(&options, |_, _| {}).unwrap().bundle.source().to_string();
    let bytecode = Bundle::from_source(source).unwrap().compile().unwrap();
    let app = App::from_bytecode(&bytecode).unwrap();

    let serve = |app: &App| match app.router.match_url("/") {
        Some(route) => match app.engine.respond(&route, &LuatRequest::new("/", "GET")).unwrap() {
            LuatResponse::Html { body, .. } => body,
            other => panic!("{other:?}"),
        },
        None => panic!("no route"),
    };

    assert_eq!(serve(&app), "<p><!-- sensitive -->hidden</p>");
    let recorder = Arc::new(Recorder::default());
    app.engine.set_sensitive_handler(Some(recorder.clone())).unwrap();
    assert_eq!(serve(&app), "<p><b>[12]</b></p>");
    assert_eq!(recorder.calls().len(), 1);
}

// (e) `{!expr}` values.

#[test]
fn value_is_escaped_like_a_plain_expression_without_a_handler() {
    assert_eq!(render("<p>{!props.x}</p>", true, true), "<p>&lt;i&gt;</p>");
    assert_eq!(render("<p>{! props.x }</p>", true, true), render("<p>{props.x}</p>", true, true));
}

#[test]
fn value_goes_to_the_handler_as_text() {
    let engine = engine();
    let recorder = install(&engine);
    let out = render_with(&engine, "<p>\n{!props.x .. \"!\"}</p>", true, true).unwrap();
    assert_eq!(out, "<p><u>hole</u></p>");
    assert_eq!(
        recorder.calls(),
        [Call::Value { expression: "props.x .. \"!\"".to_string(), line: 2 }]
    );
}

#[test]
fn value_expression_is_not_evaluated_with_a_handler() {
    let engine = engine();
    install(&engine);
    assert_eq!(render_with(&engine, "<p>{!props.nope.deeper}</p>", true, true).unwrap(), "<p><u>hole</u></p>");
}

// (f) Condition text survives the trip into the handler byte for byte.

#[test]
fn awkward_condition_text_round_trips() {
    let conditions = [
        r#"props.x == "a\"b" and props.y ~= 'c'"#,
        r"props.path == 'C:\\dir\\n' or false",
        r#"props.t and #props.items > 0 and props.s == [[a]] or props.s == [==[b]]c]==]"#,
        r#"props.x == "]]" or props.x == "--]]""#,
        "props.t and\n  props.u",
        "props.s == 'tab\there' or props.s == 'é ü 日本'",
    ];
    for condition in conditions {
        let engine = engine();
        let recorder = install(&engine);
        let tpl = format!("{{!if {condition}}}A{{/if}}");
        render_with(&engine, &tpl, true, true).unwrap();
        match recorder.calls().as_slice() {
            [Call::Branch { condition: seen, .. }] => assert_eq!(seen, condition),
            other => panic!("{condition}: {other:?}"),
        }
    }
}

#[test]
fn awkward_value_text_round_trips() {
    let engine = engine();
    let recorder = install(&engine);
    let expression = r#"props.a .. "\"" .. '\\' .. ']]'"#;
    render_with(&engine, &format!("<p>{{!{expression}}}</p>"), true, true).unwrap();
    assert_eq!(
        recorder.calls(),
        [Call::Value { expression: expression.to_string(), line: 1 }]
    );
}

// (g) Removing the handler restores inline rendering.

#[test]
fn removing_the_handler_restores_inline_rendering() {
    let engine = engine();
    let tpl = "<p>{!if props.t}A{:else}B{/if}{!props.x}</p>";
    let before = render_with(&engine, tpl, true, true).unwrap();
    install(&engine);
    assert_eq!(render_with(&engine, tpl, true, true).unwrap(), "<p><b>[7]</b><u>hole</u></p>");
    engine.set_sensitive_handler(None).unwrap();
    assert_eq!(render_with(&engine, tpl, true, true).unwrap(), before);
    assert_eq!(before, "<p><!-- sensitive -->A&lt;i&gt;</p>");
}

#[test]
fn handler_can_be_replaced() {
    let engine = engine();
    let first = install(&engine);
    let second = install(&engine);
    render_with(&engine, "{!if props.t}A{/if}", true, true).unwrap();
    assert!(first.calls().is_empty());
    assert_eq!(second.calls().len(), 1);
}

// Handler errors are render errors.

#[test]
fn handler_errors_fail_the_render() {
    let engine = engine();
    engine.set_sensitive_handler(Some(Arc::new(Failing))).unwrap();
    let err = render_with(&engine, "{!if props.t}A{/if}", true, true).unwrap_err();
    assert!(err.to_string().contains("handler refused"), "{err}");
    let err = render_with(&engine, "{!props.x}", true, true).unwrap_err();
    assert!(err.to_string().contains("handler refused"), "{err}");
}

// (h) Where `{!expr}` is not allowed or not special.

#[test]
fn value_in_an_attribute_is_a_compile_error() {
    for tpl in [
        "<a title={!props.x}>t</a>",
        "<a title=\"a {!props.x}\">t</a>",
        "<a title='{!props.x}'>t</a>",
        "<Comp title={!props.x} />",
    ] {
        let err = render_with(&engine(), tpl, true, true).unwrap_err();
        assert!(
            matches!(err, LuatError::ParseError { .. }) && err.to_string().contains("only allowed in text"),
            "{tpl}: {err}"
        );
    }
}

#[test]
fn braces_bang_in_a_script_tag_stay_literal() {
    let tpl = "<script type=\"module\">if (a) {!b && go()}</script>";
    let out = render_with(&engine(), tpl, true, true).unwrap();
    assert_eq!(out, "<script type=\"module\">if (a) {!b && go()}</script>");

    let engine = engine();
    let recorder = install(&engine);
    assert_eq!(render_with(&engine, tpl, true, true).unwrap(), out);
    assert!(recorder.calls().is_empty());
}

// `{!each}`

fn each_call(list: &str, item: &str, index: Option<&str>, body: &str, empty: Option<&str>, line: usize) -> Call {
    Call::Each {
        list: list.to_string(),
        item: item.to_string(),
        index: index.map(str::to_string),
        body_html: body.to_string(),
        empty_html: empty.map(str::to_string),
        line,
    }
}

fn value_call(expression: &str, line: usize) -> Call {
    Call::Value { expression: expression.to_string(), line }
}

#[test]
fn inline_each_shapes_match_the_previous_output() {
    // With an index.
    assert_eq!(
        render("{!each props.items as item, i}<i>{item}{i}</i>{/each}", true, true),
        "<!-- sensitive --><i>a1</i><i>b2</i>"
    );
    // {:empty} with a list that has items, and with none.
    let tpl = "{!each props.items as item}<i>{item}</i>{:empty}<u>none</u>{/each}";
    assert_eq!(render(tpl, true, true), "<!-- sensitive --><i>a</i><i>b</i>");
    let tpl = "{!each props.nothing as item}<i>{item}</i>{:empty}<u>none</u>{/each}";
    assert_eq!(render(tpl, true, true), "<!-- sensitive --><u>none</u>");
    assert_eq!(render("{!each props.nothing as item}<i>{item}</i>{/each}", true, true), "<!-- sensitive -->");
    // Nested in a plain each.
    assert_eq!(
        render("{#each props.items as a}{!each props.items as b}{a}{b}{/each}{/each}", true, true),
        "<!-- sensitive -->aaab<!-- sensitive -->babb"
    );
    // A local in the body.
    assert_eq!(
        render("{!each props.items as item}{@local z = item .. \"!\"}<b>{z}</b>{/each}", true, true),
        "<!-- sensitive --><b>a!</b><b>b!</b>"
    );
    // Sensitive blocks inside an inline each still render inline.
    assert_eq!(
        render("{!each props.items as item}{!if props.t}{item}{/if}{/each}", true, true),
        "<!-- sensitive --><!-- sensitive -->a<!-- sensitive -->b"
    );
}

#[test]
fn each_handler_receives_the_block_and_its_answer_is_written_raw() {
    let engine = engine();
    let recorder = install(&engine);
    let tpl = "<ul>\n{!each props.items as item, i}<li>{!item.name}: {props.x}</li>{:empty}<li>none</li>{/each}\n</ul>";
    let out = render_with(&engine, tpl, true, true).unwrap();
    assert_eq!(out, "<ul><ol>[11]</ol></ul>");
    assert_eq!(
        recorder.calls(),
        [
            value_call("item.name", 2),
            each_call(
                "props.items",
                "item",
                Some("i"),
                "<li><u>hole</u>: &lt;i&gt;</li>",
                Some("<li>none</li>"),
                2
            ),
        ]
    );
}

#[test]
fn each_without_index_or_empty() {
    let engine = engine();
    let recorder = install(&engine);
    render_with(&engine, "{!each props.items as item}x{/each}", true, true).unwrap();
    assert_eq!(recorder.calls(), [each_call("props.items", "item", None, "x", None, 1)]);
}

#[test]
fn each_list_is_not_evaluated_with_a_handler() {
    let tpl = "{!each props.missing.deeper as item}x{/each}";
    assert!(render_with(&engine(), tpl, true, true).is_err(), "evaluated inline without a handler");
    let engine = engine();
    let recorder = install(&engine);
    assert_eq!(render_with(&engine, tpl, true, true).unwrap(), "<ol>[20]</ol>");
    assert_eq!(recorder.calls().len(), 1);
}

#[test]
fn each_body_branches_and_values_are_handled_before_the_each() {
    let engine = engine();
    let recorder = install(&engine);
    let tpl = "{!each props.items as item}{!if item.ok}Y{:else}N{/if}|{!item.name}{/each}";
    render_with(&engine, tpl, true, true).unwrap();
    assert_eq!(
        recorder.calls(),
        [
            Call::Branch {
                condition: "item.ok".to_string(),
                then_html: "Y".to_string(),
                else_html: Some("N".to_string()),
                line: 1,
            },
            value_call("item.name", 1),
            each_call("props.items", "item", None, "<b>[7]</b>|<u>hole</u>", None, 1),
        ]
    );
}

#[test]
fn each_body_sees_outer_props_but_not_the_item_through_props() {
    let engine = engine();
    let recorder = install(&engine);
    // `x` is also an outer prop; inside the body it names the (unbound) item.
    render_with(&engine, "{!each props.items as x, n}[{props.x}|{props.n}|{x}|{n}]{props.t}{/each}", true, true)
        .unwrap();
    assert_eq!(
        recorder.calls(),
        [each_call("props.items", "x", Some("n"), "[|||]true", None, 1)]
    );
}

#[test]
fn plain_item_access_in_a_deferred_body_fails_the_render() {
    let engine = engine();
    install(&engine);
    let src = "<ul>\n{!each props.items as item}\n<li>{item.name}</li>\n{/each}\n</ul>";
    let module = engine.compile_template_string("page", src).unwrap();
    let ctx = engine.to_value(serde_json::json!({})).unwrap();
    let err = engine.render(&module, &ctx).unwrap_err().to_string();
    assert!(err.contains("attempt to index a nil value"), "{err}");
    assert!(err.contains(":3:"), "expected the template line in {err}");
}

#[test]
fn nested_each_calls_the_inner_each_first() {
    let engine = engine();
    let recorder = install(&engine);
    let tpl = "{!each props.items as a}[{!each props.items as b}{!a.v}{/each}]{/each}";
    assert_eq!(render_with(&engine, tpl, true, true).unwrap(), "<ol>[11]</ol>");
    assert_eq!(
        recorder.calls(),
        [
            value_call("a.v", 1),
            each_call("props.items", "b", None, "<u>hole</u>", None, 1),
            each_call("props.items", "a", None, "[<ol>[11]</ol>]", None, 1),
        ]
    );
}

#[test]
fn each_inside_component_children() {
    let resolver = MemoryResourceResolver::new();
    resolver.add_template("Card.luat", "<section>{@render props.children?.()}</section>".to_string());
    let engine = Engine::with_memory_cache(resolver, 8).unwrap();
    let recorder = install(&engine);
    let tpl = "<script>\n  local Card = require(\"Card.luat\")\n</script>\n<Card>{!each props.items as item}<p>{!item}</p>{/each}</Card>";
    assert_eq!(render_with(&engine, tpl, true, true).unwrap(), "<section><ol>[11]</ol></section>");
    assert_eq!(
        recorder.calls(),
        [
            value_call("item", 4),
            each_call("props.items", "item", None, "<p><u>hole</u></p>", None, 4),
        ]
    );
}

#[test]
fn each_through_page_and_layout() {
    let (engine, router) = app(&[
        ("+layout.luat", "<main>{!each props.rows as row}<i>{!row.id}</i>{/each}|{@html props.children}</main>"),
        ("+page.luat", "<ul>{!each props.rows as row, n}<li>{!row.id}</li>{:empty}<li>-</li>{/each}</ul>"),
        ("+page.server.lua", "function load() return { rows = { { id = 1 }, { id = 2 } } } end"),
    ]);
    assert_eq!(
        body(&engine, &router, "/"),
        "<main><!-- sensitive --><i>1</i><i>2</i>|<ul><!-- sensitive --><li>1</li><li>2</li></ul></main>"
    );
    let recorder = install(&engine);
    assert_eq!(body(&engine, &router, "/"), "<main><ol>[10]</ol>|<ul><ol>[10]</ol></ul></main>");
    assert_eq!(
        recorder.calls(),
        [
            value_call("row.id", 1),
            each_call("props.rows", "row", Some("n"), "<li><u>hole</u></li>", Some("<li>-</li>"), 1),
            value_call("row.id", 1),
            each_call("props.rows", "row", None, "<i><u>hole</u></i>", None, 1),
        ]
    );
}

#[cfg(feature = "filesystem")]
#[test]
fn each_applies_to_a_precompiled_bundle() {
    use luat::bundle::{build, BuildOptions};
    use luat::{App, Bundle};

    let dir = tempfile::tempdir().unwrap();
    let routes = dir.path().join("routes");
    std::fs::create_dir_all(&routes).unwrap();
    std::fs::write(
        routes.join("+page.luat"),
        "<ul>{!each props.rows as row, n}<li>{!row}</li>{:empty}<li>-</li>{/each}</ul>",
    )
    .unwrap();
    std::fs::write(routes.join("+page.server.lua"), "function load() return { rows = { 'p', 'q' } } end").unwrap();
    let options = BuildOptions {
        routes_dir: routes,
        lib_dir: None,
        app_html: None,
        module_dirs: vec![],
        host_modules: vec![],
        packages_dir: None,
        assets: None,
    };
    let source = build(&options, |_, _| {}).unwrap().bundle.source().to_string();
    let bytecode = Bundle::from_source(source).unwrap().compile().unwrap();
    let app = App::from_bytecode(&bytecode).unwrap();
    let serve = |app: &App| {
        let route = app.router.match_url("/").expect("route");
        match app.engine.respond(&route, &LuatRequest::new("/", "GET")).unwrap() {
            LuatResponse::Html { body, .. } => body,
            other => panic!("{other:?}"),
        }
    };

    assert_eq!(serve(&app), "<ul><!-- sensitive --><li>p</li><li>q</li></ul>");
    let recorder = Arc::new(Recorder::default());
    app.engine.set_sensitive_handler(Some(recorder.clone())).unwrap();
    assert_eq!(serve(&app), "<ul><ol>[10]</ol></ul>");
    assert_eq!(
        recorder.calls(),
        [
            value_call("row", 1),
            each_call("props.rows", "row", Some("n"), "<li><u>hole</u></li>", Some("<li>-</li>"), 1),
        ]
    );
}

#[test]
fn awkward_list_text_round_trips() {
    let lists = [
        r#"props.t and props.items or {"a\"b", 'c\\d', "]]"}"#,
        "props.items or\n  {}",
        r#"props.s == "[==[" and {} or props.items"#,
    ];
    for list in lists {
        let engine = engine();
        let recorder = install(&engine);
        render_with(&engine, &format!("{{!each {list} as item}}x{{/each}}"), true, true).unwrap();
        match recorder.calls().as_slice() {
            [Call::Each { list: seen, .. }] => assert_eq!(seen, list),
            other => panic!("{list}: {other:?}"),
        }
    }
}

#[test]
fn removing_the_handler_restores_the_inline_loop() {
    let engine = engine();
    let tpl = "{!each props.items as item, i}<i>{item}{i}</i>{:empty}-{/each}";
    let before = render_with(&engine, tpl, true, true).unwrap();
    install(&engine);
    assert_eq!(render_with(&engine, tpl, true, true).unwrap(), "<ol>[11]</ol>");
    engine.set_sensitive_handler(None).unwrap();
    assert_eq!(render_with(&engine, tpl, true, true).unwrap(), before);
    assert_eq!(before, "<!-- sensitive --><i>a1</i><i>b2</i>");
}

#[test]
fn each_handler_errors_fail_the_render() {
    let engine = engine();
    engine.set_sensitive_handler(Some(Arc::new(Failing))).unwrap();
    let err = render_with(&engine, "{!each props.items as item}x{/each}", true, true).unwrap_err();
    assert!(err.to_string().contains("handler refused"), "{err}");
}

// ---- Reporting sensitive content to the host ---------------------------------

fn sensitive_flag(engine: &Engine<MemoryResourceResolver>, router: &Router, path: &str) -> Option<String> {
    let route = router.match_url(path).expect("route");
    match engine.respond(&route, &LuatRequest::new(path, "GET")).unwrap() {
        LuatResponse::Html { headers, .. } => headers.get(luat::SENSITIVE_HEADER).map(str::to_string),
        other => panic!("expected html, got {other:?}"),
    }
}

#[test]
fn page_reports_sensitive_content_with_and_without_a_handler() {
    for page in [
        "<p>{!if props.f}a{/if}</p>",
        "<p>{!if props.f}a{:else}b{/if}</p>",
        "<ul>{!each props.items as i}<li>{i}</li>{/each}</ul>",
        "<p>{!props.name}</p>",
    ] {
        let (engine, router) = app(&[("+page.luat", page)]);
        assert_eq!(sensitive_flag(&engine, &router, "/").as_deref(), Some("1"), "{page}");
        install(&engine);
        assert_eq!(sensitive_flag(&engine, &router, "/").as_deref(), Some("1"), "{page} (handler)");
    }
}

#[test]
fn page_without_sensitive_content_reports_nothing() {
    let (engine, router) = app(&[("+page.luat", "<p>{#if props.f}a{/if}{props.name}</p>")]);
    assert_eq!(sensitive_flag(&engine, &router, "/"), None);
    install(&engine);
    assert_eq!(sensitive_flag(&engine, &router, "/"), None);
}

#[test]
fn sensitive_content_in_a_layout_or_component_is_reported() {
    let (engine, router) = app(&[
        ("+layout.luat", "<main>{!if props.x}L{/if}{@html props.children}</main>"),
        ("+page.luat", "<p>plain</p>"),
    ]);
    assert_eq!(sensitive_flag(&engine, &router, "/").as_deref(), Some("1"));

    let (engine, router) = app(&[
        ("Greeting.luat", "<b>{!props.name}</b>"),
        ("+page.luat", "<script>\n  local Greeting = require(\"Greeting.luat\")\n</script>\n<Greeting name=\"x\" />"),
    ]);
    assert_eq!(sensitive_flag(&engine, &router, "/").as_deref(), Some("1"));
}

#[test]
fn finalize_never_sends_the_sensitive_header() {
    let shell = luat::AppShell::default();
    let options = luat::ShellOptions::default();
    let page = LuatResponse::html(200, "<p>x</p>").with_header(luat::SENSITIVE_HEADER, "1");
    for request in [
        LuatRequest::new("/", "GET"),
        LuatRequest::new("/", "GET").with_headers(HashMap::from([("hx-boosted".to_string(), "true".to_string())])),
    ] {
        let out = luat::finalize(page.clone(), &request, &shell, &options);
        assert!(!out.headers.contains(luat::SENSITIVE_HEADER));
    }
    let fragment = page.with_header("x-luat-fragment", "1");
    let out = luat::finalize(fragment, &LuatRequest::new("/", "GET"), &shell, &options);
    assert!(!out.headers.contains(luat::SENSITIVE_HEADER));
}
