// Copyright 2019-2026 Maravilla Labs, operated by SOLUTAS GmbH, Switzerland
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

//! Turning a [`LuatResponse`] into a transport-ready HTTP response.
//!
//! Page responses are wrapped in the app shell (`src/app.html`), except for
//! form-action fragments and HTMX-boosted navigation, which get the bare
//! body. JSON, raw bodies, redirects and errors get the right status and
//! `content-type`. Hosts only have to map [`HttpResponse`] onto their HTTP
//! library.

use crate::request::LuatRequest;
use crate::response::{Headers, LuatResponse};

/// The default app shell, used when a project has no `src/app.html`.
pub const DEFAULT_APP_HTML: &str = r#"<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>%luat.title%</title>
    %luat.head%
</head>
<body>
    %luat.body%
</body>
</html>
"#;

/// The HTML document pages are rendered into. `%luat.title%`,
/// `%luat.head%` and `%luat.body%` mark where the title, extra head markup
/// and page body go; `%luat.lang%` is the page's language (see
/// [`LANG_HEADER`], `en` when the page set none).
#[derive(Debug, Clone)]
pub struct AppShell {
    template: String,
}

impl Default for AppShell {
    fn default() -> Self {
        Self::new(DEFAULT_APP_HTML)
    }
}

impl AppShell {
    /// Creates a shell from an `app.html` template.
    pub fn new(template: impl Into<String>) -> Self {
        Self {
            template: template.into(),
        }
    }

    /// Fills in the placeholders. The title is HTML-escaped; `head` and
    /// `body` are inserted as markup. Substitution is a single pass, so
    /// placeholder text inside the page content is left alone.
    pub fn render(&self, title: &str, head: &str, body: &str) -> String {
        self.render_with_lang(title, head, body, None)
    }

    /// [`render`](Self::render) for a page in `lang` (a tag accepted by
    /// [`page_lang`]). `%luat.lang%` becomes the language (`en` without
    /// one). A shell WITHOUT the placeholder gets the language on its
    /// `<html>` element instead (an existing `lang` value is replaced), so a
    /// shell written as `<html lang="en">` stays valid on every version and
    /// is right on this one.
    pub fn render_with_lang(&self, title: &str, head: &str, body: &str, lang: Option<&str>) -> String {
        let title = html_escape(title);
        let lang = lang.and_then(page_lang);
        let template: std::borrow::Cow<str> = match lang {
            Some(l) if !self.template.contains("%luat.lang%") => with_html_lang(&self.template, l),
            _ => std::borrow::Cow::Borrowed(self.template.as_str()),
        };
        let lang = lang.unwrap_or(DEFAULT_LANG);
        let mut out = String::with_capacity(self.template.len() + body.len() + head.len());
        let mut rest = template.as_ref();
        while let Some(start) = rest.find("%luat.") {
            out.push_str(&rest[..start]);
            let tail = &rest[start..];
            let (value, len) = if tail.starts_with("%luat.title%") {
                (title.as_str(), "%luat.title%".len())
            } else if tail.starts_with("%luat.head%") {
                (head, "%luat.head%".len())
            } else if tail.starts_with("%luat.body%") {
                (body, "%luat.body%".len())
            } else if tail.starts_with("%luat.lang%") {
                (lang, "%luat.lang%".len())
            } else {
                ("%luat.", "%luat.".len())
            };
            out.push_str(value);
            rest = &tail[len..];
        }
        out.push_str(rest);
        out
    }
}

/// The response header a page sets to name its language (`ctx.setHeader("x-luat-lang", "de")`). It is consumed by
/// [`finalize`] (never sent) and fills `%luat.lang%` / the shell's `<html lang>`.
pub const LANG_HEADER: &str = "x-luat-lang";

/// Header a page response ([`LuatResponse::Html`]) carries, with the value
/// `1`, when the page or its layouts rendered sensitive content (`{!if}`,
/// `{!each}` or `{!expression}`), with or without a sensitive handler. A
/// host reads it before [`finalize`], which removes it: it is never sent.
pub const SENSITIVE_HEADER: &str = "x-luat-sensitive";

/// The language of a page that names none.
pub const DEFAULT_LANG: &str = "en";

/// A page language as a BCP 47 tag the shell may print: a 2-3 letter primary language (or `x`/`i`) and subtags of 1-8
/// letters or digits, at most 35 characters in all (`de`, `de-CH`, `zh-Hant-TW`, `sr-Latn`). Anything else is `None`
/// (the default is used); a value that passes contains only `[A-Za-z0-9-]`, so it needs no escaping.
pub fn page_lang(tag: &str) -> Option<&str> {
    let tag = tag.trim();
    if tag.is_empty() || tag.len() > 35 {
        return None;
    }
    let mut parts = tag.split('-');
    let first = parts.next()?;
    let primary_ok = ((2..=3).contains(&first.len()) && first.bytes().all(|b| b.is_ascii_alphabetic()))
        || first.eq_ignore_ascii_case("x")
        || first.eq_ignore_ascii_case("i");
    if !primary_ok {
        return None;
    }
    if parts.all(|p| (1..=8).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphanumeric())) {
        Some(tag)
    } else {
        None
    }
}

/// `template` with `lang` on its first `<html ...>` start tag (replacing a `lang` attribute it has, else adding one).
/// A template without an `<html>` element is returned unchanged.
fn with_html_lang<'a>(template: &'a str, lang: &str) -> std::borrow::Cow<'a, str> {
    let lower = template.to_ascii_lowercase();
    let mut from = 0;
    let start = loop {
        let Some(i) = lower[from..].find("<html") else { return std::borrow::Cow::Borrowed(template) };
        let at = from + i;
        match lower.as_bytes().get(at + 5) {
            Some(b) if b.is_ascii_whitespace() || *b == b'>' || *b == b'/' => break at,
            _ => from = at + 5,
        }
    };
    let Some(end) = lower[start..].find('>').map(|e| start + e) else { return std::borrow::Cow::Borrowed(template) };
    // an existing lang attribute: `lang` after whitespace, then `=` (byte offsets of `lower` are those of `template`)
    let bytes = template.as_bytes();
    let skip_ws = |mut k: usize| {
        while k < end && bytes[k].is_ascii_whitespace() {
            k += 1;
        }
        k
    };
    let mut search = start + 5;
    while let Some(i) = lower[search..end].find("lang") {
        let at = search + i;
        search = at + 4;
        if !bytes[at - 1].is_ascii_whitespace() {
            continue;
        }
        let eq = skip_ws(at + 4);
        if eq >= end || bytes[eq] != b'=' {
            continue;
        }
        let v = skip_ws(eq + 1);
        let (from, to) = match bytes.get(v) {
            Some(q @ (b'"' | b'\'')) => match template[v + 1..end].find(*q as char) {
                Some(close) => (v + 1, v + 1 + close),
                None => return std::borrow::Cow::Borrowed(template),
            },
            _ => {
                let len = template[v..end].find(|c: char| c.is_ascii_whitespace() || c == '/').unwrap_or(end - v);
                (v, v + len)
            }
        };
        return std::borrow::Cow::Owned(format!("{}{}{}", &template[..from], lang, &template[to..]));
    }
    std::borrow::Cow::Owned(format!("{} lang=\"{}\"{}", &template[..start + 5], lang, &template[start + 5..]))
}

/// How pages are finalized.
#[derive(Debug, Clone)]
pub struct ShellOptions {
    /// Markup added to `%luat.head%` on every full page (stylesheets, scripts).
    pub head: String,
    /// Title used when the page did not set `view_title`.
    pub default_title: String,
}

impl Default for ShellOptions {
    fn default() -> Self {
        Self {
            head: String::new(),
            default_title: "Luat App".to_string(),
        }
    }
}

/// A response ready to be written to the wire.
#[derive(Debug, Clone)]
pub struct HttpResponse {
    /// HTTP status code.
    pub status: u16,
    /// Headers, including `content-type`.
    pub headers: Headers,
    /// Body bytes.
    pub body: Vec<u8>,
    /// True when `body` is a full HTML document built from the app shell
    /// (hosts may inject scripts, e.g. for live reload).
    pub document: bool,
}

/// Finalizes `response` for `request`.
pub fn finalize(response: LuatResponse, request: &LuatRequest, shell: &AppShell, options: &ShellOptions) -> HttpResponse {
    match response {
        LuatResponse::Html {
            status,
            mut headers,
            body,
        } => {
            let is_fragment = headers.remove("x-luat-fragment").is_some();
            // for the host only, read before finalizing
            headers.remove(SENSITIVE_HEADER);
            let title = headers.remove("x-luat-title");
            // the page's language: never sent as a header, only printed into the shell
            let lang = headers.remove(LANG_HEADER);
            default_content_type(&mut headers, "text/html; charset=utf-8");

            if is_fragment {
                if let Some(title) = title {
                    headers.insert("x-luat-title", title);
                }
                return plain(status, headers, body.into_bytes());
            }
            let title = title.unwrap_or_else(|| options.default_title.clone());
            if request.header("hx-boosted") == Some("true") {
                headers.insert("hx-title", title);
                return plain(status, headers, body.into_bytes());
            }
            HttpResponse {
                status,
                headers,
                body: shell.render_with_lang(&title, &options.head, &body, lang.as_deref()).into_bytes(),
                document: true,
            }
        }
        LuatResponse::Json {
            status,
            mut headers,
            body,
        } => {
            default_content_type(&mut headers, "application/json");
            let bytes = serde_json::to_vec(&body).unwrap_or_else(|_| b"null".to_vec());
            plain(status, headers, bytes)
        }
        LuatResponse::Body { status, headers, body } => plain(status, headers, body),
        LuatResponse::Redirect {
            status,
            location,
            mut headers,
        } => {
            headers.insert("location", location);
            plain(status, headers, Vec::new())
        }
        LuatResponse::Error {
            status,
            message,
            mut headers,
        } => {
            headers.insert("content-type", "text/html; charset=utf-8");
            plain(status, headers, error_document(status, &message).into_bytes())
        }
    }
}

fn plain(status: u16, headers: Headers, body: Vec<u8>) -> HttpResponse {
    HttpResponse {
        status,
        headers,
        body,
        document: false,
    }
}

fn default_content_type(headers: &mut Headers, content_type: &str) {
    if !headers.contains("content-type") {
        headers.insert("content-type", content_type);
    }
}

/// A minimal standalone error page, used when there is no `+error.luat`.
fn error_document(status: u16, message: &str) -> String {
    let message = html_escape(message);
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head><meta charset=\"UTF-8\"><title>{status}</title></head>\n\
         <body style=\"font-family: system-ui, sans-serif; padding: 2rem\"><h1>{status}</h1><p>{message}</p></body>\n</html>\n"
    )
}

/// Escapes text for use in HTML content and attribute values.
pub fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(r: &HttpResponse) -> &str {
        std::str::from_utf8(&r.body).unwrap()
    }

    #[test]
    fn shell_substitutes_once_and_escapes_title() {
        let shell = AppShell::new("<title>%luat.title%</title>%luat.head%|%luat.body%|%luat.other%");
        let out = shell.render("<b>Hi</b>", "<link>", "content mentions %luat.title%");
        assert_eq!(
            out,
            "<title>&lt;b&gt;Hi&lt;/b&gt;</title><link>|content mentions %luat.title%|%luat.other%"
        );
    }

    #[test]
    fn full_page_uses_view_title_and_shell() {
        let response = LuatResponse::html(200, "<p>x</p>").with_header("x-luat-title", "Post");
        let out = finalize(response, &LuatRequest::new("/", "GET"), &AppShell::default(), &ShellOptions::default());
        assert!(out.document);
        assert!(body(&out).contains("<title>Post</title>"));
        assert!(!out.headers.contains("x-luat-title"));
        assert_eq!(out.headers.get("content-type"), Some("text/html; charset=utf-8"));
    }

    #[test]
    fn fragments_and_boosted_requests_skip_the_shell() {
        let shell = AppShell::default();
        let opts = ShellOptions::default();
        let fragment = LuatResponse::html(200, "<li>new</li>").with_header("x-luat-fragment", "1");
        let out = finalize(fragment, &LuatRequest::new("/", "POST"), &shell, &opts);
        assert_eq!((body(&out), out.document), ("<li>new</li>", false));

        let boosted_request = LuatRequest::new("/", "GET")
            .with_headers([("HX-Boosted".to_string(), "true".to_string())].into());
        let page = LuatResponse::html(200, "<main/>").with_header("x-luat-title", "T");
        let out = finalize(page, &boosted_request, &shell, &opts);
        assert_eq!((body(&out), out.headers.get("hx-title")), ("<main/>", Some("T")));
    }

    #[test]
    fn the_page_language_fills_the_placeholder_or_the_html_element() {
        let page = |lang: &str| LuatResponse::html(200, "<p>x</p>").with_header(LANG_HEADER, lang);
        let get = LuatRequest::new("/", "GET");
        let opts = ShellOptions::default();

        let shell = AppShell::new("<html lang=\"%luat.lang%\"><body>%luat.body%</body></html>");
        let out = finalize(page("de-CH"), &get, &shell, &opts);
        assert_eq!(body(&out), "<html lang=\"de-CH\"><body><p>x</p></body></html>");
        assert!(!out.headers.contains(LANG_HEADER), "the header is consumed, never sent");
        let none = finalize(LuatResponse::html(200, "<p>x</p>"), &get, &shell, &opts);
        assert!(body(&none).starts_with("<html lang=\"en\">"), "no language: the default");
        let bad = finalize(page("de\"><script>"), &get, &shell, &opts);
        assert!(body(&bad).starts_with("<html lang=\"en\">"), "an invalid tag is never printed");

        // a shell without the placeholder: the <html> element gets the language; the body is never touched
        let plain_shell = AppShell::new("<!DOCTYPE html>\n<HTML class=\"x\" lang='en'><body>%luat.body%</body></HTML>");
        let out = finalize(LuatResponse::html(200, "<html lang=\"xx\">").with_header(LANG_HEADER, "fr"), &get, &plain_shell, &opts);
        assert_eq!(body(&out), "<!DOCTYPE html>\n<HTML class=\"x\" lang='fr'><body><html lang=\"xx\"></body></HTML>");
        let no_attr = AppShell::new("<html><body>%luat.body%</body></html>");
        assert_eq!(body(&finalize(page("it"), &get, &no_attr, &opts)), "<html lang=\"it\"><body><p>x</p></body></html>");
        let data_lang = AppShell::new("<html data-lang=\"q\" lang=en>%luat.body%</html>");
        assert_eq!(body(&finalize(page("de"), &get, &data_lang, &opts)), "<html data-lang=\"q\" lang=de><p>x</p></html>");
        assert_eq!(AppShell::default().render("t", "", "b").matches("lang=\"en\"").count(), 1, "unchanged without a language");

        // boosted and fragment responses have no shell: nothing to fill, and the header is still not sent
        let boosted = LuatRequest::new("/", "GET").with_headers([("HX-Boosted".to_string(), "true".to_string())].into());
        assert!(!finalize(page("de"), &boosted, &shell, &opts).headers.contains(LANG_HEADER));
    }

    #[test]
    fn page_lang_accepts_bcp47_tags_only() {
        for ok in ["en", "de", "de-CH", "zh-Hant-TW", "sr-Latn", "gsw", "x-klingon", "es-419"] {
            assert_eq!(page_lang(ok), Some(ok), "{ok}");
        }
        for bad in ["", "e", "english", "de_CH", "de-", "de--CH", "de CH", "de\"", "a-123456789", "<b>", &"a".repeat(36)] {
            assert_eq!(page_lang(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn errors_keep_status_and_escape_message() {
        let out = finalize(
            LuatResponse::error(404, "<script>"),
            &LuatRequest::new("/", "GET"),
            &AppShell::default(),
            &ShellOptions::default(),
        );
        assert_eq!(out.status, 404);
        assert!(body(&out).contains("&lt;script&gt;"));
    }

    #[test]
    fn redirects_keep_cookies() {
        let mut response = LuatResponse::redirect("/home");
        response.headers_mut().append("set-cookie", "a=1");
        let out = finalize(response, &LuatRequest::new("/", "POST"), &AppShell::default(), &ShellOptions::default());
        assert_eq!(out.status, 302);
        assert_eq!(out.headers.get("location"), Some("/home"));
        assert_eq!(out.headers.get("set-cookie"), Some("a=1"));
    }
}
