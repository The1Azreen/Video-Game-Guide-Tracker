//! Contents pages: a guide's index page, whose links lead to one page per chapter / quest
//! (Neoseeker wikis, Fandom, multi-page walkthroughs). Each link becomes a checklist item that
//! opens its own page, under the heading or list group it sits in.

use crate::model::Step;

/// One link found in the page's main content.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    /// "Walkthrough Part One › Cai's Path"
    pub section: String,
    pub text: String,
    pub url: String,
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find(name) {
        let at = from + i;
        from = at + name.len();
        // a whole attribute name, followed by =
        let before_ok = at == 0 || !lower.as_bytes()[at - 1].is_ascii_alphanumeric() && lower.as_bytes()[at - 1] != b'-';
        let rest = tag[at + name.len()..].trim_start();
        if !before_ok || !rest.starts_with('=') {
            continue;
        }
        let v = rest[1..].trim_start();
        let (q, body) = match v.chars().next()? {
            '"' => ('"', &v[1..]),
            '\'' => ('\'', &v[1..]),
            _ => (' ', v),
        };
        let end = body.find(|c: char| c == q || (q == ' ' && c == '>')).unwrap_or(body.len());
        return Some(crate::online::decode_entities(&body[..end]));
    }
    None
}

/// The page's own address, as a saved copy records it: the canonical link, og:url, or the
/// browser's "saved from url=" note.
pub fn page_url(html: &str) -> Option<String> {
    let head = &html[..html.len().min(200_000)];
    for (i, _) in head.match_indices("<link").chain(head.match_indices("<meta")) {
        let end = head[i..].find('>').map_or(head.len(), |e| i + e);
        let tag = &head[i..end];
        let t = tag.to_ascii_lowercase();
        if t.contains("rel=\"canonical\"") || t.contains("rel='canonical'") || t.contains("rel=canonical") {
            if let Some(u) = attr(tag, "href").filter(|u| u.starts_with("http")) {
                return Some(u);
            }
        }
        if t.contains("og:url") {
            if let Some(u) = attr(tag, "content").filter(|u| u.starts_with("http")) {
                return Some(u);
            }
        }
    }
    // Chrome / Edge: <!-- saved from url=(0071)https://... -->
    let i = head.find("saved from url=(")?;
    let rest = &head[i + "saved from url=(".len()..];
    let rest = &rest[rest.find(')')? + 1..];
    let end = rest.find(|c: char| c.is_whitespace() || c == '-').unwrap_or(rest.len());
    Some(rest[..end].to_string()).filter(|u| u.starts_with("http"))
}

/// For comparing addresses: no scheme, no "www.", no query or #fragment, no trailing slash, lower case.
pub fn same_page_key(url: &str) -> String {
    let u = url.trim();
    let u = u.split_once("://").map_or(u, |(_, r)| r);
    let u = u.strip_prefix("www.").unwrap_or(u);
    let u = u.split(['?', '#']).next().unwrap_or(u);
    u.trim_end_matches('/').to_lowercase()
}

fn host(url: &str) -> String {
    let u = url.split_once("://").map_or(url, |(_, r)| r);
    u.split('/').next().unwrap_or("").trim_start_matches("www.").to_lowercase()
}

/// A link's address made absolute against the page's.
fn absolute(href: &str, base: &str) -> Option<String> {
    let h = href.trim();
    if h.starts_with("http://") || h.starts_with("https://") {
        return Some(h.to_string());
    }
    let (scheme, rest) = base.split_once("://")?;
    let origin = format!("{scheme}://{}", rest.split('/').next()?);
    if let Some(r) = h.strip_prefix("//") {
        return Some(format!("{scheme}://{r}"));
    }
    if h.starts_with('/') {
        return Some(format!("{origin}{h}"));
    }
    if h.is_empty() || h.starts_with('#') || h.contains(':') {
        return None;
    }
    let dir = base.split(['?', '#']).next()?.rsplit_once('/').map_or(base, |(d, _)| d);
    Some(format!("{dir}/{h}"))
}

fn clean(s: &str) -> String {
    let t = crate::online::decode_entities(s);
    crate::checklist::plain_quotes(&t.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// Where the guide's own content is: an <article>, a wiki body, or <main>.
fn content_range(html: &str) -> (usize, usize) {
    let lower = html.to_ascii_lowercase();
    let start = ["class=\"mw-parser-output", "<article", "class=\"entry-content", "class=\"post-content", "class=\"article-body", "<main"]
        .iter()
        .filter_map(|m| lower.find(m))
        .min()
        .unwrap_or(0);
    // the comments (and everything after) aren't part of the guide
    let end = ["newpp limit report", "id=\"comments", "id=\"section-comments", "class=\"comments", "<footer"]
        .iter()
        .filter_map(|m| lower[start..].find(m).map(|i| start + i))
        .min()
        .unwrap_or(html.len());
    (start, end)
}

/// The links in the page's content, with the heading / list group each sits under. Links to
/// other sites, to edit pages and to pages that don't exist yet are left out.
pub fn links(html: &str, page: &str) -> Vec<Link> {
    let (start, end) = content_range(html);
    let src = &html[start..end];
    let site = host(page);
    let mut out: Vec<Link> = Vec::new();
    let mut heading = String::new();
    // list groups: the text of each open <li> before its nested list, one per list level
    let mut li_text: Vec<String> = Vec::new();
    let mut groups: Vec<String> = Vec::new();
    let mut in_p: Option<String> = None;
    let mut in_h: Option<String> = None;
    let mut link: Option<(String, String)> = None;
    let mut i = 0;
    let bytes = src.as_bytes();
    while i < src.len() {
        if bytes[i] != b'<' {
            let next = src[i..].find('<').map_or(src.len(), |n| i + n);
            let text = &src[i..next];
            if let Some((_, t)) = &mut link {
                t.push_str(text);
            } else if let Some(h) = &mut in_h {
                h.push_str(text);
            } else if let Some(p) = &mut in_p {
                p.push_str(text);
            } else if let Some(t) = li_text.last_mut() {
                t.push_str(text);
            }
            i = next;
            continue;
        }
        if src[i..].starts_with("<!--") {
            i = src[i..].find("-->").map_or(src.len(), |e| i + e + 3);
            continue;
        }
        let close = src[i..].find('>').map_or(src.len(), |e| i + e);
        let tag = &src[i + 1..close];
        i = close + 1;
        let closing = tag.starts_with('/');
        let name: String = tag.trim_start_matches('/').chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
        match (name.as_str(), closing) {
            ("script" | "style", false) => {
                i = src[i..].to_ascii_lowercase().find(&format!("</{name}")).map_or(src.len(), |e| i + e);
            }
            ("h1" | "h2" | "h3" | "h4" | "h5", false) => in_h = Some(String::new()),
            ("h1" | "h2" | "h3" | "h4" | "h5", true) => {
                if let Some(h) = in_h.take() {
                    let h = clean(&h);
                    if !h.is_empty() {
                        heading = h;
                        groups.clear();
                    }
                }
            }
            ("p", false) => in_p = Some(String::new()),
            ("p", true) => {
                // a short paragraph on its own reads as a heading ("Part Two")
                if let Some(p) = in_p.take() {
                    let p = clean(&p);
                    if !p.is_empty() && p.chars().count() <= 50 && !p.ends_with('.') && li_text.is_empty() {
                        heading = p;
                        groups.clear();
                    }
                }
            }
            ("li", false) => li_text.push(String::new()),
            ("li", true) => {
                li_text.pop();
            }
            ("ul" | "ol", false) => {
                // a list inside an <li>: that item's text names the group
                if let Some(t) = li_text.last() {
                    let g = clean(t);
                    groups.truncate(li_text.len() - 1);
                    if !g.is_empty() {
                        while groups.len() < li_text.len() - 1 {
                            groups.push(String::new());
                        }
                        groups.push(g);
                    }
                }
            }
            ("ul" | "ol", true) => {
                groups.truncate(li_text.len());
            }
            ("a", false) => {
                let t = tag.to_ascii_lowercase();
                let skip = t.contains("class=\"new\"") || t.contains("redlink");
                let href = attr(tag, "href").filter(|_| !skip).and_then(|h| absolute(&h, page));
                link = Some((href.unwrap_or_default(), String::new()));
            }
            ("a", true) => {
                if let Some((url, text)) = link.take() {
                    let text = clean(&text);
                    let ok = !url.is_empty()
                        && !text.is_empty()
                        && !li_text.is_empty()
                        && host(&url) == site
                        && !url.contains("?edit")
                        && !url.contains("action=edit")
                        && !url.contains("/File:")
                        && same_page_key(&url) != same_page_key(page);
                    if ok && !out.iter().any(|l| same_page_key(&l.url) == same_page_key(&url)) {
                        let mut parts: Vec<String> = Vec::new();
                        if !heading.is_empty() {
                            parts.push(heading.clone());
                        }
                        parts.extend(groups.iter().filter(|g| !g.is_empty()).cloned());
                        out.push(Link { section: parts.join(" \u{203a} "), text, url });
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// A contents page has a good number of links in lists.
pub fn looks_like_contents(links: &[Link]) -> bool {
    links.len() >= 8
}

/// The links as checklist items, each opening its own page.
pub fn steps(links: &[Link]) -> Vec<Step> {
    links
        .iter()
        .map(|l| Step { section: l.section.clone(), anchor: l.text.clone(), url: l.url.clone(), ..Step::task(l.text.clone()) })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HUB: &str = r#"<html><head><link rel="canonical" href="https://www.neoseeker.com/game/walkthrough" /></head><body>
<nav><ul><li><a href="https://www.neoseeker.com/pc/">PC</a></li></ul></nav>
<article id="wiki-content"><div class="mw-parser-output">
<p>Welcome to our walkthrough. It covers everything.</p>
<p><br />
Walkthrough Part One
</p>
<ul><li>Prologue
<ul><li><a href="https://www.neoseeker.com/game/walkthrough/Chapter_One" title="x">Chapter 1 - The White Bird</a></li>
<li><a href="/game/walkthrough/Chapter_Two">Chapter 2 - The Ruined Land</a></li></ul></li>
<li>Cai&#39;s Path
<ul><li><a href="https://www.neoseeker.com/game/walkthrough/Cai_One">Chapter 1 - Uproar in Ribeira</a></li>
<li><a href="https://www.neoseeker.com/game/walkthrough/Cai_Ten?edit" class="new">Chapter 10 - Not yet</a></li></ul></li></ul>
<p>Part Two
</p>
<ul><li><a href="https://www.neoseeker.com/game/walkthrough/Part_Two_One">Chapter 1 - The Battle of Klytius Plains</a></li>
<li><a href="https://elsewhere.com/x">An outside link</a></li></ul>
<!-- NewPP limit report -->
</div></article>
<div id="comments"><ul><li><a href="https://www.neoseeker.com/members/x">someone</a></li></ul></div>
</body></html>"#;

    #[test]
    fn a_contents_page_becomes_linked_items() {
        assert_eq!(page_url(HUB).as_deref(), Some("https://www.neoseeker.com/game/walkthrough"));
        let l = links(HUB, "https://www.neoseeker.com/game/walkthrough");
        let got: Vec<(&str, &str)> = l.iter().map(|l| (l.section.as_str(), l.text.as_str())).collect();
        assert_eq!(
            got,
            [
                ("Walkthrough Part One \u{203a} Prologue", "Chapter 1 - The White Bird"),
                ("Walkthrough Part One \u{203a} Prologue", "Chapter 2 - The Ruined Land"),
                ("Walkthrough Part One \u{203a} Cai's Path", "Chapter 1 - Uproar in Ribeira"),
                ("Part Two", "Chapter 1 - The Battle of Klytius Plains"),
            ]
        );
        assert_eq!(l[1].url, "https://www.neoseeker.com/game/walkthrough/Chapter_Two", "relative links made whole");
        let s = steps(&l);
        assert_eq!(s[2].url, "https://www.neoseeker.com/game/walkthrough/Cai_One");
        assert!(!looks_like_contents(&l), "4 links is a short page, not a contents page");
    }

    #[test]
    fn addresses() {
        assert_eq!(same_page_key("https://www.Neoseeker.com/a/b/?x=1#top"), "neoseeker.com/a/b");
        assert_eq!(page_url("<!-- saved from url=(0029)https://example.com/guide/x -->\n<html>").as_deref(), Some("https://example.com/guide/x"));
        assert_eq!(page_url(r#"<meta property="og:url" content="https://a.com/p">"#).as_deref(), Some("https://a.com/p"));
        assert_eq!(absolute("page2.html", "https://a.com/guide/index.html").as_deref(), Some("https://a.com/guide/page2.html"));
        assert_eq!(absolute("#top", "https://a.com/x"), None);
    }
}
