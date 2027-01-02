//! Markdown, with the HTML in it.

use dux_scene::{Color, FontSpec, HAlign};
use pulldown_cmark::{Alignment, CodeBlockKind, Event, Options, Parser, Tag as MarkTag, TagEnd};

use super::{Block, Builder, Code, Document, INDENT, Image, ListStyle, Mark, Stand, html, table};

/// How much room Qt leaves around a paragraph, for a font with a size in points.
pub fn paragraph_gap(points: Option<f64>) -> f64 {
    (points.unwrap_or(0.0).floor() * 2.0 / 3.0).floor()
}

/// `gap` is above and below a paragraph, but not of a heading or code.
pub fn markdown(source: &str, font: &FontSpec, link_color: Color, gap: f64) -> Document {
    let mut b = Builder::new(font, link_color);
    let options = Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS;
    // The tags of raw HTML, and the styles around what is open.
    let (mut stack, mut outer) = (Vec::new(), Vec::new());
    // A picture comes with its description, which isn't shown. Qt leaves out one without.
    let mut picture = None;
    let mut columns = Vec::new();
    b.gap = gap;
    for (event, range) in Parser::new_ext(source, options).into_offset_iter() {
        let at = range.start;
        match event {
            Event::Start(tag) => {
                outer.push(b.style.clone());
                match tag {
                    MarkTag::Paragraph => b.end(0.0),
                    MarkTag::Table(of) => {
                        columns = of;
                        b.start_table(table::markdown());
                    }
                    MarkTag::TableHead => {
                        b.start_row(table::Row::default());
                        b.style.look.set_weight(700);
                    }
                    MarkTag::TableRow => b.start_row(table::Row::default()),
                    MarkTag::TableCell => {
                        let column = b.start_cell(table::cell());
                        // Qt aligns all but the head.
                        if b.style.look.font.weight != 700 {
                            b.style.align = match columns.get(column) {
                                Some(Alignment::Center) => Some(HAlign::Center),
                                Some(Alignment::Right) => Some(HAlign::Right),
                                _ => None,
                            };
                        }
                    }
                    MarkTag::Heading { level, .. } => {
                        b.end(0.0);
                        b.gap = 0.0;
                        b.heading(level as usize);
                    }
                    MarkTag::BlockQuote(_) => {
                        b.end(0.0);
                        b.style.left += INDENT;
                        b.style.right += INDENT;
                        b.style.quote += 1;
                    }
                    MarkTag::CodeBlock(kind) => {
                        b.end(0.0);
                        b.gap = 0.0;
                        b.fixed();
                        b.style.block = b.style.look.clone();
                        (b.style.pre, b.style.keep) = (true, true);
                        b.style.code = Some(match kind {
                            CodeBlockKind::Fenced(language) => Code::Fenced((*language).into()),
                            CodeBlockKind::Indented => Code::Indented,
                        });
                    }
                    MarkTag::List(first) => {
                        b.end(0.0);
                        let style = match (first, source.as_bytes().get(at)) {
                            (Some(_), _) => {
                                let digits = source[at..].trim_start_matches(|c: char| c.is_ascii_digit());
                                ListStyle::Numbers(b'1', if digits.starts_with(')') { ')' } else { '.' })
                            }
                            (_, Some(b'*')) => ListStyle::Mark(Mark::Circle),
                            (_, Some(b'+')) => ListStyle::Mark(Mark::Square),
                            _ => ListStyle::Mark(Mark::Disc),
                        };
                        b.start_list(style, first.unwrap_or(1) as usize);
                    }
                    MarkTag::Item => {
                        b.end(0.0);
                        b.item = b.next_item();
                    }
                    // An underscore underlines.
                    MarkTag::Emphasis | MarkTag::Strong if source.as_bytes()[at] == b'_' => {
                        b.style.look.set_underline(true);
                    }
                    MarkTag::Emphasis => b.style.look.set_italic(true),
                    MarkTag::Strong => b.style.look.set_weight(700),
                    MarkTag::Strikethrough => b.style.look.set_strikeout(true),
                    MarkTag::Image { dest_url, title, .. } => picture = Some((dest_url.to_string(), title.to_string())),
                    MarkTag::Link { dest_url, title, .. } => b.link(&dest_url, &title),
                    _ => {}
                }
            }
            Event::End(tag) => {
                b.style = outer.pop().unwrap_or_else(|| b.style.clone());
                match tag {
                    TagEnd::List(_) => {
                        b.lists.pop();
                        b.end(0.0);
                    }
                    TagEnd::Item => b.item = None,
                    TagEnd::Image => picture = None,
                    TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::CodeBlock => {
                        b.end(0.0);
                        b.gap = gap;
                    }
                    TagEnd::TableCell => b.end_cell(),
                    TagEnd::TableHead | TagEnd::TableRow => b.end_row(),
                    TagEnd::Table => b.end_table(),
                    _ => {}
                }
            }
            Event::Text(t) | Event::Code(t) if picture.is_some() => {
                if !t.is_empty()
                    && let Some((source, title)) = picture.replace(Default::default()).filter(|p| !p.0.is_empty())
                {
                    b.image(Image {
                        at: 0,
                        source,
                        alt: t.to_string(),
                        title,
                        width: None,
                        height: None,
                        stand: Stand::Bottom,
                        room: Default::default(),
                    });
                }
            }
            Event::Text(t) if b.style.keep => b.text(&t),
            Event::Text(t) => linked(&mut b, &t),
            Event::Code(t) => {
                let style = b.style.clone();
                b.fixed();
                b.push(&t);
                b.blank = false;
                b.style = style;
            }
            Event::Html(t) | Event::InlineHtml(t) => html::read(&mut b, &mut stack, &t),
            Event::SoftBreak | Event::HardBreak if picture.is_some() => {}
            Event::SoftBreak => b.text(" "),
            Event::HardBreak => b.end(0.0),
            Event::Rule => {
                b.gap = 0.0;
                if b.blocks.is_empty() {
                    b.blocks.push(Block::default());
                }
                b.rule();
                b.gap = gap;
            }
            Event::TaskListMarker(done) => {
                if let Some(i) = &mut b.item {
                    i.task = Some(done);
                }
            }
            _ => {}
        }
    }
    b.done()
}

/// Text, with addresses in it as links.
fn linked(b: &mut Builder, mut text: &str) {
    while b.style.look.link.is_none()
        && let Some(at) = ["http://", "https://", "www."].iter().filter_map(|p| text.find(p)).min()
    {
        let url = &text[at..];
        let end = url.find(|c: char| c.is_whitespace() || c == '<').unwrap_or(url.len());
        let url = url[..end].trim_end_matches(['.', ',', ':', ';', '!', '?', ')', '\'', '"']);
        let before = text[..at].chars().next_back();
        if before.is_some_and(char::is_alphanumeric) || !url.contains('.') {
            let end = at + url.len();
            b.push(&text[..end]);
            text = &text[end..];
            continue;
        }
        b.push(&text[..at]);
        let style = b.style.clone();
        b.link(&if url.starts_with("www.") { format!("http://{url}") } else { url.into() }, "");
        b.push(url);
        b.style = style;
        text = &text[at + url.len()..];
    }
    b.push(text);
    b.blank = false;
}

#[test]
fn a_description_over_two_lines_is_not_shown() {
    for source in ["![a\nb](x.png) c", "![a  \nb](x.png) c"] {
        let doc = markdown(source, &FontSpec::default(), Color::BLACK, 0.0);
        let text: Vec<&str> = doc.blocks.iter().map(|b| b.text.as_str()).collect();
        assert_eq!(text, ["\u{fffc} c"], "{source:?}");
    }
}
