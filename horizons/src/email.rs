use mail_parser::MessageParser;
use std::{fs, io::Read, path::Path};

#[derive(Clone, Debug)]
pub struct Email {
    pub title: String,
    pub notes: String,
}

const MAX_BYTES: u64 = 25 * 1024 * 1024;
const INVALID: &str = "Could not read this email. Try saving it as an .eml file first.";

pub fn read(path: &Path) -> Result<Email, &'static str> {
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("eml"))
    {
        return Err("Drop a message in .eml format.");
    }
    if !fs::symlink_metadata(path).is_ok_and(|m| m.is_file()) {
        return Err(INVALID);
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(MAX_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|_| INVALID)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("Email exceeds 25 MiB. Try a copy without attachments.");
    }
    parse(&bytes)
}

fn parse(bytes: &[u8]) -> Result<Email, &'static str> {
    let msg = MessageParser::default().parse(bytes).ok_or(INVALID)?;
    let sender = msg
        .from()
        .and_then(|list| list.first())
        .and_then(|m| m.address().or_else(|| m.name()));
    let subject = msg
        .subject()
        .unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let title = if !subject.is_empty() {
        subject
    } else if let Some(from) = sender {
        format!("Email from {from}")
    } else if msg.message_id().is_some() || msg.date().is_some() {
        "Email without a subject".into()
    } else {
        return Err(INVALID);
    };
    let body = msg.body_text(0).unwrap_or_default();
    if body.len() > 128 * 1024 || title.len() > 2048 {
        return Err("Email text is too long. Try a shorter message.");
    }
    let html = msg
        .html_body()
        .find(|part| matches!(part.kind(), mail_parser::PartKind::Html))
        .and_then(|part| part.text());
    let notes = crate::reader::message(
        sender,
        msg.date().map(|d| d.to_rfc822()),
        html.as_deref(),
        &body,
    );
    if notes.len() > 128 * 1024 {
        return Err("Converted message exceeds 128 KiB. Try a shorter message.");
    }
    Ok(Email { title, notes })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mime_and_attachment() {
        let msg = parse(b"From: A <a@example.org>\r\nSubject: =?UTF-8?Q?Caf=C3=A9?=\r\nContent-Type: multipart/mixed; boundary=x\r\n\r\n--x\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\nMeet=20today\r\n--x\r\nContent-Type: text/plain\r\nContent-Disposition: attachment; filename=a.txt\r\n\r\nprivate\r\n--x--\r\n").unwrap();
        assert_eq!(msg.title, "Café");
        assert_eq!(msg.notes, "From: a@example.org\n\nMeet today");
    }

    #[test]
    fn multipart_uses_formatted_message_and_editable_text() {
        let mail = parse(b"Subject: Report\nContent-Type: multipart/alternative; boundary=s\n\n--s\nContent-Type: text/plain\n\nRead the report.\n--s\nContent-Type: text/html\n\n<p>Read the <a href=\"https://example.org/report\">report</a>.</p>\n--s--\n").unwrap();
        assert_eq!(mail.notes, "Read the [report](https://example.org/report).");
        assert!(mail.notes.contains("https://example.org/report"));
    }

    #[test]
    fn html_without_subject() {
        let msg =
            parse(b"From: a@example.org\nContent-Type: text/html\n\n<p>Review <b>draft</b></p>")
                .unwrap();
        assert_eq!(msg.title, "Email from a@example.org");
        assert!(msg.notes.contains("Review **draft**"));
        assert!(!msg.notes.contains("<b>"));

        assert!(parse(b"not an email").is_err());
        assert!(read(Path::new("other.txt")).is_err());
    }
}
