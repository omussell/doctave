//! Markdown parsing pipeline.
//!
//! Parses with the `markdown` crate (markdown-rs, CommonMark + GFM) and layers
//! Doctave's extensions on top: heading anchors, mermaid/math blocks, callouts,
//! emoji shortcodes, and link rewriting. HTML is rendered safely by markdown-rs
//! (raw HTML is escaped), so no separate sanitizer pass is needed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use markdown::mdast::Node;
use regex::Regex;
use url::{ParseError, Url};

use lazy_static::lazy_static;

#[derive(Debug, PartialEq, Clone)]
pub struct Markdown {
    pub as_html: String,
    pub headings: Vec<Heading>,
    pub links: Vec<Link>,
}

#[derive(Debug, PartialEq, Clone)]
pub struct Heading {
    pub title: String,
    pub anchor: String,
    pub level: u32,
}

#[derive(Debug, PartialEq, Clone)]
pub struct Link {
    pub title: String,
    pub url: UrlType,
}

#[derive(Debug, PartialEq, Clone)]
pub enum UrlType {
    Local(PathBuf),
    Remote(Url),
}

#[derive(Debug, PartialEq, Clone)]
pub struct ParseOptions {
    /// Changes the root URL for any links that point to the current domain.
    pub url_root: String,
    pub link_rewrite_rules: HashMap<String, String>,
    pub url_params: HashMap<String, String>,
}

impl Default for ParseOptions {
    fn default() -> Self {
        ParseOptions {
            url_root: String::from("/"),
            link_rewrite_rules: HashMap::new(),
            url_params: HashMap::new(),
        }
    }
}

pub fn parse(input: &str, opts: Option<ParseOptions>) -> Markdown {
    let parse_opts = opts.unwrap_or_default();

    let tree = markdown::to_mdast(input, &parse_options())
        .expect("Failed to parse markdown");

    let mut headings = vec![];
    let mut links = vec![];
    collect_headings(&tree, &mut headings);
    collect_links(&tree, &mut links, &parse_opts);

    let rendered_input = apply_emojis(input, &tree);

    let mut html = markdown::to_html_with_options(&rendered_input, &html_options())
        .expect("Failed to render markdown");

    html = transform_code_blocks(&html);
    html = transform_callouts(&html);
    html = apply_heading_anchors(&html, &headings);
    html = rewrite_html_urls(&html, &parse_opts);

    Markdown {
        as_html: html,
        headings,
        links,
    }
}

fn parse_options() -> markdown::ParseOptions {
    markdown::ParseOptions {
        constructs: markdown::Constructs {
            gfm_table: true,
            gfm_task_list_item: true,
            gfm_strikethrough: true,
            ..markdown::Constructs::default()
        },
        ..markdown::ParseOptions::default()
    }
}

fn html_options() -> markdown::Options {
    markdown::Options {
        parse: parse_options(),
        compile: markdown::CompileOptions::default(),
    }
}

fn collect_headings(node: &Node, headings: &mut Vec<Heading>) {
    if let Node::Heading(heading) = node {
        let mut title = String::new();
        let mut anchor = String::new();
        collect_heading_parts(node, &mut title, &mut anchor);

        headings.push(Heading {
            title,
            anchor,
            level: heading.depth as u32,
        });
    }

    if let Some(children) = node.children() {
        for child in children {
            collect_headings(child, headings);
        }
    }
}

fn collect_heading_parts(node: &Node, title: &mut String, anchor: &mut String) {
    match node {
        Node::Text(t) => {
            title.push_str(&t.value);
            push_anchor_chunk(anchor, &t.value);
        }
        Node::InlineCode(c) => {
            title.push_str(&c.value);
            push_anchor_chunk(anchor, &c.value);
        }
        _ => {
            if let Some(children) = node.children() {
                for child in children {
                    collect_heading_parts(child, title, anchor);
                }
            }
        }
    }
}

fn push_anchor_chunk(anchor: &mut String, text: &str) {
    if !anchor.is_empty() {
        anchor.push('-');
    }

    anchor.push_str(&text.trim().to_lowercase().replace(" ", "-"));
}

fn collect_links(node: &Node, links: &mut Vec<Link>, opts: &ParseOptions) {
    if let Node::Link(link) = node {
        let rewritten = rewrite_url(&link.url, opts);

        if let Some(url) = classify_url(&rewritten) {
            let mut title = String::new();
            collect_link_title(node, &mut title);
            links.push(Link { title, url });
        }

        // Don't descend into links: nested images are handled by
        // collect_link_title, and links can't nest.
        return;
    }

    if let Some(children) = node.children() {
        for child in children {
            collect_links(child, links, opts);
        }
    }
}

fn collect_link_title(node: &Node, out: &mut String) {
    match node {
        Node::Text(t) => out.push_str(&t.value),
        Node::InlineCode(c) => out.push_str(&c.value),
        Node::Image(i) => out.push_str(&i.alt),
        _ => {
            if let Some(children) = node.children() {
                for child in children {
                    collect_link_title(child, out);
                }
            }
        }
    }
}

fn rewrite_url(url: &str, opts: &ParseOptions) -> String {
    if let Some(rewritten) = opts.link_rewrite_rules.get(url) {
        return rewritten.clone();
    }

    if Path::new(url).starts_with("/") {
        let mut rewritten = opts.url_root.trim_end_matches('/').to_string();
        rewritten.push_str(url);
        rewritten
    } else {
        url.to_string()
    }
}

fn classify_url(url: &str) -> Option<UrlType> {
    match Url::parse(url) {
        Ok(parsed) => Some(UrlType::Remote(parsed)),
        Err(ParseError::EmptyHost) | Err(ParseError::RelativeUrlWithoutBase) => {
            Some(UrlType::Local(PathBuf::from(url)))
        }
        Err(_) => None,
    }
}

/// Replaces `:shortcode:` emoji patterns, but only inside text nodes (never
/// inside code blocks or URLs), mirroring the old event-based behavior.
fn apply_emojis(input: &str, tree: &Node) -> String {
    let mut ranges = vec![];
    collect_text_ranges(tree, &mut ranges);

    let mut out = String::new();
    let mut last = 0;

    for (start, end) in ranges {
        if start > last {
            out.push_str(&input[last..start]);
        }
        out.push_str(&convert_emojis(&input[start..end]));
        last = end;
    }

    out.push_str(&input[last..]);
    out
}

fn collect_text_ranges(node: &Node, ranges: &mut Vec<(usize, usize)>) {
    if let Node::Text(_) = node {
        if let Some(position) = node.position() {
            ranges.push((position.start.offset, position.end.offset));
        }
    }

    if let Some(children) = node.children() {
        for child in children {
            collect_text_ranges(child, ranges);
        }
    }
}

fn convert_emojis(input: &str) -> String {
    let mut acc = String::with_capacity(input.len());
    let mut parsing_emoji = false;
    let mut emoji_identifier = String::new();

    for c in input.chars() {
        match (c, parsing_emoji) {
            (':', false) => parsing_emoji = true,
            (':', true) => {
                if let Some(emoji) = emojis::get_by_shortcode(&emoji_identifier) {
                    acc.push_str(emoji.as_str());
                } else {
                    acc.push(':');
                    acc.push_str(&emoji_identifier);
                    acc.push(':');
                }

                parsing_emoji = false;
                emoji_identifier.truncate(0);
            }
            (_, true) => emoji_identifier.push(c),
            (_, false) => acc.push(c),
        }
    }

    if parsing_emoji {
        acc.push(':');
        acc.push_str(&emoji_identifier);
    }

    acc
}

/// Transforms mermaid and math fenced code blocks into their div wrappers.
fn transform_code_blocks(html: &str) -> String {
    let mut out = html
        .replace(
            "<pre><code class=\"language-mermaid\">",
            "<div class=\"mermaid\">\n",
        )
        .replace("<pre><code class=\"language-math\">", "<div class=\"math\">\n");

    let closing = Regex::new("(?s)(<div class=\"(?:mermaid|math)\">)(.*?)(</code></pre>)").unwrap();
    out = closing
        .replace_all(&out, "$1$2</div>")
        .into_owned();

    out
}

lazy_static! {
    static ref CALLOUT_PATTERN_START: Regex =
        Regex::new(r"^\{%\s*(\w+)\s*(.*?)\s*%\}").unwrap();
    static ref CALLOUT_PATTERN_END: Regex = Regex::new(r"\{%\s*end\s*%\}").unwrap();
    static ref PARAGRAPH: Regex = Regex::new("(?s)<p>(.*?)</p>").unwrap();
    static ref ATTRIBUTE_URL: Regex = Regex::new(r#"(href|src)="([^"]*)""#).unwrap();
}

fn callout_css_class(kind: &str) -> Option<&'static str> {
    match kind {
        "info" | "notice" => Some("info"),
        "success" => Some("success"),
        "warn" | "warning" => Some("warning"),
        "error" => Some("error"),
        _ => None,
    }
}

/// Rewrites `{% type [title] %} ... {% end %}` paragraph structures into
/// callout divs.
fn transform_callouts(html: &str) -> String {
    let mut out = String::new();
    let mut last = 0;
    let mut in_callout = false;

    for caps in PARAGRAPH.captures_iter(html) {
        let whole = caps.get(0).unwrap();
        out.push_str(&html[last..whole.start()]);
        last = whole.end();

        let mut piece = caps[1].to_string();

        if !in_callout {
            let trimmed = piece.trim_start();
            if let Some(captures) = CALLOUT_PATTERN_START.captures(trimmed) {
                if let Some(css) = callout_css_class(&captures[1]) {
                    let match_end = captures.get(0).unwrap().end();
                    let title = captures[2].trim().to_string();
                    let rest = trimmed[match_end..].to_string();

                    in_callout = true;
                    piece = rest;

                    out.push_str(&format!("<div class=\"callout {}\">", css));

                    if !title.is_empty() {
                        out.push_str(&format!(
                            "<p class=\"callout-title\">{}</p>",
                            title
                        ));
                    }
                }
            }
        }

        if in_callout {
            if let Some(end) = CALLOUT_PATTERN_END.find(&piece) {
                let before = &piece[..end.start()];
                if !before.trim().is_empty() {
                    out.push_str(&format!("<p>{}</p>", before));
                }
                out.push_str("</div>");
                in_callout = false;
                piece = piece[end.end()..].to_string();
            }
        }

        if !piece.trim().is_empty() {
            out.push_str(&format!("<p>{}</p>", piece));
        }
    }

    out.push_str(&html[last..]);
    out
}

/// Adds `id` attributes to heading tags, matching the collected anchors.
fn apply_heading_anchors(html: &str, headings: &[Heading]) -> String {
    let heading_tag = Regex::new("<h([1-6])>").unwrap();
    let mut next = 0;

    heading_tag
        .replace_all(html, |caps: &regex::Captures| {
            if let Some(heading) = headings.get(next) {
                next += 1;
                format!("<h{} id=\"{}\">", &caps[1], heading.anchor)
            } else {
                caps[0].to_string()
            }
        })
        .into_owned()
}

fn rewrite_html_urls(html: &str, opts: &ParseOptions) -> String {
    if opts.link_rewrite_rules.is_empty()
        && (opts.url_root.is_empty() || opts.url_root == "/")
        && opts.url_params.is_empty()
    {
        return html.to_string();
    }

    ATTRIBUTE_URL
        .replace_all(html, |caps: &regex::Captures| {
            let attribute = &caps[1];
            let unescaped = unescape_attribute(&caps[2]);
            let mut rewritten = rewrite_url(&unescaped, opts);

            // Only links (href) get query parameters appended, matching the
            // original behavior where images (src) are never parameterized.
            if attribute == "href" && !opts.url_params.is_empty() && is_in_local_domain(&rewritten) {
                rewritten.push_str(&append_parameters(opts));
            }

            format!("{}=\"{}\"", attribute, escape_attribute(&rewritten))
        })
        .into_owned()
}

fn append_parameters(opts: &ParseOptions) -> String {
    let mut appended = String::from("?");

    let mut position = 0;
    let length = opts.url_params.len();

    for (key, value) in &opts.url_params {
        appended.push_str(key);
        appended.push('=');
        appended.push_str(value);

        position += 1;
        if position != length {
            // Escape the separator for HTML attributes.
            appended.push_str("&amp;");
        }
    }

    appended
}

fn is_in_local_domain(url_string: &str) -> bool {
    match Url::parse(url_string) {
        Ok(url) => url.host().is_none(),
        Err(ParseError::RelativeUrlWithoutBase) => true,
        Err(ParseError::EmptyHost) => true,
        Err(_) => false,
    }
}

fn unescape_attribute(value: &str) -> String {
    value
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
}

fn escape_attribute(value: &str) -> String {
    let mut out = String::with_capacity(value.len());

    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }

    out
}

#[cfg(test)]
mod test {
    use super::*;

    fn assert_matches(actual: &str, expected: &str) {
        let normalize = |s: &str| s.trim().replace("\n", "").replace(" ", "");
        assert_eq!(
            normalize(actual),
            normalize(expected),
            "Expected and actual did not match:\n == ACTUAL ==============\n{}\n == EXPECTED ============\n{}",
            actual,
            expected
        );
    }

    #[test]
    fn parses_a_markdown_doc() {
        let input = indoc! {"
        # My heading

        Some content

        ## Some other heading
        "};

        let Markdown {
            as_html,
            headings,
            links: _,
        } = parse(&input, None);

        assert_eq!(
            as_html.trim(),
            indoc! {"
                <h1 id=\"my-heading\">My heading</h1>
                <p>Some content</p>
                <h2 id=\"some-other-heading\">Some other heading</h2>
            "}
            .trim()
        );

        assert_eq!(
            headings,
            vec![
                Heading {
                    title: "My heading".to_string(),
                    anchor: "my-heading".to_string(),
                    level: 1,
                },
                Heading {
                    title: "Some other heading".to_string(),
                    anchor: "some-other-heading".to_string(),
                    level: 2,
                }
            ]
        );
    }

    #[test]
    fn optionally_rewrites_link_root_path() {
        let input = indoc! {"
        [an link](/foo/bar)
        "};

        let Markdown { as_html, .. } = parse(&input, None);
        assert!(as_html.contains("<p><a href=\"/foo/bar\">an link</a></p>"));

        let mut options = ParseOptions::default();
        options.url_root = "/other/root".to_owned();

        let Markdown { as_html, .. } = parse(&input, Some(options));
        assert!(as_html.contains("<p><a href=\"/other/root/foo/bar\">an link</a></p>"));
    }

    #[test]
    fn does_not_rewrite_non_absolute_urls() {
        let input = indoc! {"
        [an link](https://www.google.com)
        "};

        let mut options = ParseOptions::default();
        options.url_root = "/other/root".to_owned();

        let Markdown { as_html, .. } = parse(&input, Some(options.clone()));
        assert!(as_html.contains("<a href=\"https://www.google.com\">an link</a>"));

        let input = indoc! {"
        [an link](relative/link)
        "};

        let Markdown { as_html, .. } = parse(&input, Some(options));
        assert!(as_html.contains("<a href=\"relative/link\">an link</a>"));
    }

    #[test]
    fn rewrites_any_image_that_has_an_explicit_rewrite_mapping() {
        let input = indoc! {"
        ![an image](/assets/cat.jpg)
        "};

        let mut options = ParseOptions::default();
        options.link_rewrite_rules.insert(
            "/assets/cat.jpg".to_owned(),
            "https://example.com/cat.jpg".to_owned(),
        );

        let Markdown { as_html, .. } = parse(&input, Some(options));
        assert!(as_html.contains("<img src=\"https://example.com/cat.jpg\""));
    }

    #[test]
    fn rewrites_any_link_that_has_an_explicit_rewrite_mapping() {
        let input = indoc! {"
        [an document](/assets/plans.pdf)
        "};

        let mut options = ParseOptions::default();
        options.link_rewrite_rules.insert(
            "/assets/plans.pdf".to_owned(),
            "https://example.com/plans.pdf".to_owned(),
        );

        let Markdown { as_html, .. } = parse(&input, Some(options));
        assert!(as_html.contains("<a href=\"https://example.com/plans.pdf\">an document</a>"));
    }

    #[test]
    fn appends_parameters_to_the_end_of_urls() {
        let input = indoc! {"
        [an link](relative/link)
        "};

        let mut options = ParseOptions::default();
        options.url_params.insert("base".to_owned(), "123".to_owned());

        let Markdown { as_html, .. } = parse(&input, Some(options));
        assert!(as_html.contains("<a href=\"relative/link?base=123\">an link</a>"));
    }

    #[test]
    fn appends_multiple_parameters_to_the_end_of_urls() {
        let input = indoc! {"
        [an link](relative/link)
        "};

        let mut options = ParseOptions::default();
        options.url_params.insert("bases".to_owned(), "are".to_owned());
        options.url_params.insert("belong".to_owned(), "tous".to_owned());

        let Markdown { as_html, .. } = parse(&input, Some(options));
        assert!(as_html.contains("bases=are"));
        assert!(as_html.contains("belong=tous"));
        assert!(as_html.contains("&amp;"));
    }

    #[test]
    fn appends_multiple_parameters_to_the_end_of_absolute_urls() {
        let input = indoc! {"
        [an link](/absolute/link)
        "};

        let mut options = ParseOptions::default();
        options.url_params.insert("base".to_owned(), "123".to_owned());

        let Markdown { as_html, .. } = parse(&input, Some(options));
        assert!(as_html.contains("<a href=\"/absolute/link?base=123\">an link</a>"));
    }

    #[test]
    fn does_not_append_params_to_urls_with_a_specific_domain() {
        let input = indoc! {"
        [an link](http://www.example.com/)
        "};

        let mut options = ParseOptions::default();
        options.url_params.insert("bases".to_owned(), "are".to_owned());
        options.url_params.insert("belong".to_owned(), "tous".to_owned());

        let Markdown { as_html, .. } = parse(&input, Some(options));
        assert!(as_html.contains("<a href=\"http://www.example.com/\">an link</a>"));
        assert!(!as_html.contains("bases=are"));
    }

    #[test]
    fn sanitizes_input() {
        let input = indoc! {"
        <script>
        alert('I break you');
        </script>
        "};

        let Markdown { as_html, .. } = parse(&input, None);
        assert!(as_html.contains("&lt;script&gt;"));
        assert!(!as_html.contains("<script>"));
    }

    #[test]
    fn allows_mermaid_blocks() {
        let input = indoc! {"
        ```mermaid
        graph TD;
            A-->B;
            A--&gt;C;
        ```
        "};

        let Markdown { as_html, .. } = parse(&input, None);
        assert!(as_html.contains("<div class=\"mermaid\">"));
        assert!(as_html.contains("A--&gt;B;"));
        assert!(as_html.contains("</div>"));
        assert!(!as_html.contains("<pre>"));
    }

    #[test]
    fn allows_code_blocks() {
        let input = indoc! {"
        ```ruby
        1 + 1
        ```
        "};

        let Markdown { as_html, .. } = parse(&input, None);
        assert!(as_html.contains("<pre><code class=\"language-ruby\">1 + 1\n</code></pre>"));
    }

    #[test]
    fn it_detects_math_blocks() {
        let input = indoc! {"
        ```math
        \\f\\relax{x} = \\int_{-\\infty}^\\infty
        ```
        "};

        let Markdown { as_html, .. } = parse(&input, None);
        assert!(as_html.contains("class=\"math\""));
        assert!(as_html.contains("f\\relax{x}"));
        assert!(!as_html.contains("<pre>"));
    }

    #[test]
    fn gathers_a_list_of_links_on_the_page() {
        let input = indoc! {"
        [foo](/bar)

        [Example](https://www.example.com)
        "};

        let Markdown { links, .. } = parse(&input, None);
        assert_eq!(
            links,
            vec![
                Link {
                    title: "foo".to_string(),
                    url: UrlType::Local("/bar".into())
                },
                Link {
                    title: "Example".to_string(),
                    url: UrlType::Remote(Url::parse("https://www.example.com").unwrap())
                }
            ]
        );
    }

    #[test]
    fn gathers_the_internal_text_of_a_link() {
        let input = indoc! {"
        [**BOLD**](/bar)
        [![AltText](/src/foo)](/bar)
        ## [AnHeader](/bar)
        "};

        let Markdown { links, .. } = parse(&input, None);
        assert_eq!(
            links,
            vec![
                Link {
                    title: "BOLD".to_string(),
                    url: UrlType::Local("/bar".into())
                },
                Link {
                    title: "AltText".to_string(),
                    url: UrlType::Local("/bar".into())
                },
                Link {
                    title: "AnHeader".to_string(),
                    url: UrlType::Local("/bar".into())
                }
            ]
        );
    }

    #[test]
    fn detects_emojis() {
        let input = indoc! {"
        I am :grinning:.
        "};

        let Markdown { as_html, .. } = parse(&input, None);
        assert!(as_html.contains("<p>I am 😀.</p>"));
    }

    #[test]
    fn detects_emojis_in_links() {
        let input = indoc! {"
        [:grinning:](/foo)
        "};

        let Markdown { as_html, .. } = parse(&input, None);
        assert!(as_html.contains("<p><a href=\"/foo\">😀</a></p>"));
    }

    #[test]
    fn leaves_the_emoji_identifier_alone_if_it_is_not_recognised() {
        let input = indoc! {"
        Look at this :idonotexist:
        "};

        let Markdown { as_html, .. } = parse(&input, None);
        assert!(as_html.contains("Look at this :idonotexist:"));
    }

    #[test]
    fn ignores_identifiers_that_do_not_end() {
        let input = indoc! {"
        Look at this :stop
        "};

        let Markdown { as_html, .. } = parse(&input, None);
        assert!(as_html.contains("Look at this :stop"));
    }

    #[test]
    fn supports_callout_blocks() {
        let kinds = [
            ("info", "info"),
            ("notice", "info"),
            ("success", "success"),
            ("warn", "warning"),
            ("warning", "warning"),
            ("error", "error"),
        ];

        for (kind, css) in kinds {
            let input = format!(
                "{{% {} An Note %}}\n\nThe content\n\nMore content\n\n{{% end %}}\n",
                kind
            );

            let Markdown { as_html, .. } = parse(&input, None);

            let expected = format!(
                "<div class=\"callout {}\"><p class=\"callout-title\">An Note</p>\n<p>The content</p>\n<p>More content</p>\n</div>",
                css
            );

            assert_matches(&as_html, &expected);
        }
    }

    #[test]
    fn callouts_dont_need_space_after_starting() {
        let input = indoc! {"
        {% warning An Note %}
        The content
        {% end %}
        "};

        let Markdown { as_html, .. } = parse(&input, None);

        let expected = indoc! {"
        <div class=\"callout warning\"><p class=\"callout-title\">An Note</p>
        <p>The content
        </p></div>"};

        assert_matches(&as_html, &expected);
    }

    #[test]
    fn callouts_can_have_stuff_after_it() {
        let input = indoc! {"
        {% warning An Note %}
        The content
        {% end %}

        Moar
        "};

        let Markdown { as_html, .. } = parse(&input, None);

        let expected = indoc! {"
        <div class=\"callout warning\">
            <p class=\"callout-title\">An Note</p>
            <p>The content</p>
        </div>
        <p>Moar</p>
        "};

        assert_matches(&as_html, &expected);
    }

    #[test]
    fn callouts_cannot_be_nested() {
        let input = indoc! {"
        {% warning An Warning %}
        {% info An Info %}
        The content
        {% end %}
        More content
        {% end %}
        "};

        let Markdown { as_html, .. } = parse(&input, None);

        let expected = indoc! {"
        <div class=\"callout warning\">
            <p class=\"callout-title\">An Warning</p>
            <p>
                {% info An Info %}
                The content
            </p>
        </div>
        <p>
            More content
            {% end %}
        </p>"
        };

        assert_matches(&as_html, &expected);
    }

    #[test]
    fn callouts_can_contain_images() {
        let input = indoc! {"
        {% info An Info %}
        ![an pic](/cat.jpg)
        {% end %}
        "};

        let Markdown { as_html, .. } = parse(&input, None);

        let expected = indoc! {"
        <div class=\"callout info\">
            <p class=\"callout-title\">An Info</p>
            <p><img src=\"/cat.jpg\" alt=\"an pic\" /></p>
        </div>"};

        assert_matches(&as_html, &expected);
    }

    #[test]
    fn supports_github_style_markdown_checkboxes() {
        let input = indoc! {"
        * [ ] Incomplete
        * [x] Complete
        "};

        let Markdown { as_html, .. } = parse(&input, None);

        assert!(as_html.contains("<input"));
        assert!(as_html.contains("type=\"checkbox\""));
        assert!(as_html.contains("Incomplete"));
        assert!(as_html.contains("checked"));
    }

    #[test]
    fn supports_tables() {
        let input = indoc! {"
        | a | b |
        | - | - |
        | 1 | 2 |
        "};

        let Markdown { as_html, .. } = parse(&input, None);
        assert!(as_html.contains("<table>"));
        assert!(as_html.contains("<td>1</td>"));
    }

    #[test]
    fn supports_strikethrough() {
        let input = indoc! {"
        ~~gone~~
        "};

        let Markdown { as_html, .. } = parse(&input, None);
        assert!(as_html.contains("<del>gone</del>"));
    }

    #[test]
    fn code_blocks_in_headings_included_in_heading_titles() {
        // https://github.com/Doctave/doctave/issues/15
        let input = indoc! {"
        # Foo `bar` baz
        "};

        let Markdown { headings, .. } = parse(&input, None);

        let heading = headings.get(0).unwrap();
        assert_eq!(heading.title, "Foo bar baz");
        assert_eq!(heading.anchor, "foo-bar-baz");
    }

    #[test]
    fn does_not_convert_emojis_inside_code_blocks() {
        let input = indoc! {"
        ```
        :grinning:
        ```
        "};

        let Markdown { as_html, .. } = parse(&input, None);
        assert!(as_html.contains(":grinning:"));
    }
}