//! A notification as the XML Windows takes a toast as. Only Windows uses it, but nothing in it
//! needs Windows, so it is built and tested everywhere.
//!
//! The toast and its buttons are activated by protocol: Windows opens their link instead of
//! calling the app back. A callback reaches only a running app whose toast is still on screen,
//! while a link also works from the notification center and starts the app if need be.

use std::fmt::Write;

use crate::{Links, Notice, OPEN};

/// Text as XML holds it. In an attribute a line break must be written out, or it is read back
/// as a space.
fn escaped(text: &str, attribute: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\n' if attribute => out.push_str("&#10;"),
            '\t' if attribute => out.push_str("&#9;"),
            '\r' => {}
            '\n' | '\t' => out.push(character),
            // XML has no way to hold the other control characters, and one of them makes Windows
            // refuse the whole toast. A message can well contain some: colour codes of a terminal.
            character if character.is_control() => {}
            '\u{fffe}' | '\u{ffff}' => {}
            character => out.push(character),
        }
    }
    out
}

fn text(value: &str) -> String {
    escaped(value, false)
}

fn attribute(value: &str) -> String {
    escaped(value, true)
}

/// A file's path as the address Windows loads a toast's picture from. Characters outside ASCII
/// stay as they are: Windows reads them, and has not always read their escaped form as UTF-8.
fn file_address(path: &str) -> String {
    let mut address = String::with_capacity(path.len() + 8);
    // A network path already starts with the two slashes that go before the server's name.
    address.push_str(if path.starts_with(r"\\") {
        "file:"
    } else {
        "file:///"
    });
    for character in path.chars() {
        match character {
            '\\' => address.push('/'),
            ' ' => address.push_str("%20"),
            '%' => address.push_str("%25"),
            '#' => address.push_str("%23"),
            '?' => address.push_str("%3F"),
            character => address.push(character),
        }
    }
    address
}

pub(crate) fn toast_xml(notice: &Notice, links: &Links) -> String {
    let mut xml = String::new();
    let link = |tag: &str, action: &str| attribute(&links.to(tag, action));
    // Writing to a String cannot fail.
    let _ = write!(
        xml,
        r#"<toast activationType="protocol" launch="{}">"#,
        link(&notice.tag, OPEN)
    );
    // The heading the notification center files the toast under, with the others of its group.
    if let Some(group) = &notice.group {
        let _ = write!(
            xml,
            r#"<header id="{}" title="{}" arguments="{}" activationType="protocol"/>"#,
            attribute(&group.id),
            attribute(&group.title),
            link(&group.id, OPEN)
        );
    }
    xml.push_str(r#"<visual><binding template="ToastGeneric">"#);
    // Without a title of its own the toast starts with its text: the heading above it already
    // names the group.
    if let Some(title) = notice.title.as_deref().filter(|title| !title.is_empty()) {
        let _ = write!(xml, "<text>{}</text>", text(title));
    }
    let _ = write!(xml, "<text>{}</text>", text(&notice.body));
    if let Some(image) = &notice.image {
        let _ = write!(
            xml,
            r#"<image placement="hero" src="{}"/>"#,
            attribute(&file_address(&image.to_string_lossy()))
        );
    }
    xml.push_str("</binding></visual>");
    if !notice.buttons.is_empty() {
        xml.push_str("<actions>");
        for button in &notice.buttons {
            let _ = write!(
                xml,
                r#"<action content="{}" activationType="protocol" arguments="{}"/>"#,
                attribute(&button.label),
                link(&notice.tag, &button.action)
            );
        }
        xml.push_str("</actions>");
    }
    xml.push_str("</toast>");
    xml
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::{Button, Group};

    const CODE: &str = "0123456789abcdef0123456789abcdef";

    fn links() -> Links {
        Links::new("ntfyshuo", CODE)
    }

    fn notice() -> Notice {
        Notice {
            tag: "m42".to_owned(),
            group: Some(Group {
                id: "s3".to_owned(),
                title: "alerts".to_owned(),
            }),
            title: Some("Disk almost full".to_owned()),
            body: "92% used".to_owned(),
            image: None,
            buttons: Vec::new(),
        }
    }

    #[test]
    fn the_toast_and_its_heading_open_links() {
        assert_eq!(
            toast_xml(&notice(), &links()),
            format!(
                concat!(
                    r#"<toast activationType="protocol" launch="ntfyshuo://notification/{code}/m42/open">"#,
                    r#"<header id="s3" title="alerts" arguments="ntfyshuo://notification/{code}/s3/open" activationType="protocol"/>"#,
                    r#"<visual><binding template="ToastGeneric">"#,
                    "<text>Disk almost full</text><text>92% used</text>",
                    "</binding></visual></toast>"
                ),
                code = CODE
            )
        );
    }

    #[test]
    fn buttons_and_the_picture_are_part_of_it() {
        let mut full = notice();
        full.image = Some(PathBuf::from(
            r"C:\Users\Jo Doe\AppData\Local\app\attachments\42\abc\50% #1 相機.png",
        ));
        full.buttons = vec![
            Button {
                action: "a0".to_owned(),
                label: "Open door".to_owned(),
            },
            Button {
                action: "link".to_owned(),
                label: "開啟連結".to_owned(),
            },
        ];
        let xml = toast_xml(&full, &links());
        assert!(xml.contains(
            r#"<image placement="hero" src="file:///C:/Users/Jo%20Doe/AppData/Local/app/attachments/42/abc/50%25%20%231%20相機.png"/>"#
        ));
        assert!(xml.contains(&format!(
            concat!(
                "<actions>",
                r#"<action content="Open door" activationType="protocol" arguments="ntfyshuo://notification/{code}/m42/a0"/>"#,
                r#"<action content="開啟連結" activationType="protocol" arguments="ntfyshuo://notification/{code}/m42/link"/>"#,
                "</actions></toast>"
            ),
            code = CODE
        )));
    }

    #[test]
    fn a_notification_without_a_title_starts_with_its_text() {
        let mut untitled = notice();
        untitled.title = None;
        let xml = toast_xml(&untitled, &links());
        assert!(xml.contains(r#"<binding template="ToastGeneric"><text>92% used</text></binding>"#));

        // One that belongs to no group has no heading either.
        untitled.group = None;
        let xml = toast_xml(&untitled, &links());
        assert!(!xml.contains("<header"));
        assert!(xml.contains("<text>92% used</text>"));
    }

    #[test]
    fn what_a_publisher_wrote_cannot_break_out_of_the_xml() {
        let mut hostile = notice();
        hostile.title = Some(r#"</text><action arguments="calc.exe"/> & 'more'"#.to_owned());
        hostile.body = "line one\nline two\r\n\u{1b}[31mred\u{1b}[0m\u{0}\u{ffff}".to_owned();
        hostile.group = Some(Group {
            id: "s3".to_owned(),
            title: "a \"quoted\"\n<topic>".to_owned(),
        });
        hostile.buttons = vec![Button {
            action: "a0".to_owned(),
            label: "\"/><toast>".to_owned(),
        }];
        let xml = toast_xml(&hostile, &links());
        assert!(xml.contains(
            "<text>&lt;/text&gt;&lt;action arguments=&quot;calc.exe&quot;/&gt; &amp; &apos;more&apos;</text>"
        ));
        assert!(xml.contains("<text>line one\nline two\n[31mred[0m</text>"));
        assert!(xml.contains(r#"title="a &quot;quoted&quot;&#10;&lt;topic&gt;""#));
        assert!(xml.contains(r#"content="&quot;/&gt;&lt;toast&gt;""#));
        // Nothing but what the app wrote itself is an element.
        assert_eq!(xml.matches("<action ").count(), 1);
        assert_eq!(xml.matches("<toast ").count(), 1);
    }

    #[test]
    fn a_picture_on_a_network_share_keeps_its_server() {
        assert_eq!(
            file_address(r"\\server\share\photo.png"),
            "file://server/share/photo.png"
        );
    }
}
