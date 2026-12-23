//! Outlook's `.msg` files: a compound file with one stream per property.
//! <https://learn.microsoft.com/openspecs/exchange_server_protocols/ms-oxmsg>
use super::{INVALID, build};
use crate::domain::Email;
use chrono::{DateTime, Local};
use encoding_rs::{Encoding, UTF_8, WINDOWS_1252};
use std::io::{Cursor, Read};

pub const SIGNATURE: &[u8] = &[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
const PROPERTIES: &str = "__properties_version1.0";

const SUBJECT: u16 = 0x0037;
const SENT: u16 = 0x0039;
const AUTHOR_NAME: u16 = 0x0042;
const RECEIVED: u16 = 0x0E06;
const SENDER_NAME: u16 = 0x0C1A;
const SENDER_ADDRESS: u16 = 0x0C1F;
const BODY: u16 = 0x1000;
const HTML: u16 = 0x1013;
const SENDER_SMTP: u16 = 0x5D01;
const AUTHOR_SMTP: u16 = 0x5D02;
const HTML_CODEPAGE: u16 = 0x3FDE;
const TEXT_CODEPAGE: u16 = 0x3FFD;

struct Message<'a> {
    file: cfb::CompoundFile<Cursor<&'a [u8]>>,
    properties: Vec<u8>,
}

pub fn parse(bytes: &[u8]) -> Result<Email, &'static str> {
    let file = cfb::CompoundFile::open(Cursor::new(bytes)).map_err(|_| INVALID)?;
    let mut msg = Message {
        file,
        properties: vec![],
    };
    msg.properties = msg.stream(PROPERTIES).ok_or(INVALID)?;

    let mut sender = None;
    // Exchange fills the plain address with an internal directory name, not an email address.
    for id in [AUTHOR_SMTP, SENDER_SMTP, SENDER_ADDRESS] {
        sender = sender.or_else(|| msg.text(id).filter(|address| address.contains('@')));
    }
    for id in [AUTHOR_NAME, SENDER_NAME] {
        sender = sender.or_else(|| msg.text(id));
    }
    let html = msg.html();
    build(
        &msg.text(SUBJECT).unwrap_or_default(),
        sender.as_deref(),
        msg.time(SENT).or_else(|| msg.time(RECEIVED)),
        html.as_deref(),
        &msg.text(BODY).unwrap_or_default(),
        true,
    )
}

impl Message<'_> {
    fn stream(&mut self, name: &str) -> Option<Vec<u8>> {
        let mut data = Vec::new();
        // The file is already in memory, but a damaged one can claim any length.
        self.file
            .open_stream(format!("/{name}"))
            .ok()?
            .take(super::MAX_BYTES)
            .read_to_end(&mut data)
            .ok()?;
        Some(data)
    }

    fn property(&mut self, id: u16, kind: u16) -> Option<Vec<u8>> {
        self.stream(&format!("__substg1.0_{id:04X}{kind:04X}"))
    }

    /// Text is UTF-16, or in the message's own code page in older files.
    fn text(&mut self, id: u16) -> Option<String> {
        let text = if let Some(data) = self.property(id, 0x001F) {
            encoding_rs::UTF_16LE
                .decode_without_bom_handling(&data)
                .0
                .into_owned()
        } else {
            let data = self.property(id, 0x001E)?;
            self.encoding(&[TEXT_CODEPAGE, HTML_CODEPAGE])
                .decode(&data)
                .0
                .into_owned()
        };
        let text = text.trim_end_matches('\0');
        (!text.trim().is_empty()).then(|| text.to_owned())
    }

    fn html(&mut self) -> Option<String> {
        let Some(data) = self.property(HTML, 0x0102) else {
            return self.text(HTML);
        };
        let html = self.encoding(&[HTML_CODEPAGE]).decode(&data).0;
        (!html.trim().is_empty()).then(|| html.into_owned())
    }

    /// Fixed-size values sit in one stream: a 32-byte header, then 16-byte
    /// entries of type, id, flags and value.
    fn fixed(&self, id: u16, kind: u16) -> Option<[u8; 8]> {
        let tag = [kind.to_le_bytes(), id.to_le_bytes()].concat();
        self.properties
            .get(32..)?
            .as_chunks::<16>()
            .0
            .iter()
            .find(|entry| entry[..4] == tag)
            .and_then(|entry| entry[8..].try_into().ok())
    }

    fn encoding(&self, ids: &[u16]) -> &'static Encoding {
        ids.iter()
            .filter_map(|id| self.fixed(*id, 0x0003))
            .find_map(|v| encoding(u32::from_le_bytes([v[0], v[1], v[2], v[3]])))
            .unwrap_or(WINDOWS_1252)
    }

    /// Windows counts 100 ns steps from 1601.
    fn time(&self, id: u16) -> Option<String> {
        let ticks = u64::from_le_bytes(self.fixed(id, 0x0040)?);
        let seconds = i64::try_from(ticks / 10_000_000).ok()? - 11_644_473_600;
        let time = DateTime::from_timestamp(seconds, 0).filter(|_| ticks > 0)?;
        Some(time.with_timezone(&Local).to_rfc2822())
    }
}

fn encoding(codepage: u32) -> Option<&'static Encoding> {
    let label = match codepage {
        65001 => return Some(UTF_8),
        874 | 1250..=1258 => format!("windows-{codepage}"),
        28592..=28606 => format!("iso-8859-{}", codepage - 28590),
        932 => "shift_jis".into(),
        936 => "gbk".into(),
        949 | 51949 => "euc-kr".into(),
        950 => "big5".into(),
        20866 => "koi8-r".into(),
        21866 => "koi8-u".into(),
        50220..=50222 => "iso-2022-jp".into(),
        51932 => "euc-jp".into(),
        54936 => "gb18030".into(),
        // Windows-1252 also covers ASCII and ISO 8859-1.
        _ => return None,
    };
    Encoding::for_label(label.as_bytes())
}

/// Builds a `.msg` from property streams and fixed values.
#[cfg(test)]
pub fn sample(streams: &[(&str, &[u8])], fixed: &[(u32, u64)]) -> Vec<u8> {
    use std::io::Write;
    let mut file = cfb::CompoundFile::create(Cursor::new(Vec::new())).unwrap();
    let mut properties = vec![0; 32];
    for (tag, value) in fixed {
        properties.extend(tag.to_le_bytes());
        properties.extend([0; 4]);
        properties.extend(value.to_le_bytes());
    }
    file.create_stream(format!("/{PROPERTIES}"))
        .unwrap()
        .write_all(&properties)
        .unwrap();
    for (tag, data) in streams {
        file.create_stream(format!("/__substg1.0_{tag}"))
            .unwrap()
            .write_all(data)
            .unwrap();
    }
    file.flush().unwrap();
    file.into_inner().into_inner()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(text: &str) -> Vec<u8> {
        text.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    #[test]
    fn reads_message_from_exchange() {
        let bytes = sample(
            &[
                ("0037001F", &wide("RE: Café  budget")),
                ("0C1F001F", &wide("/O=EXCHANGELABS/CN=RECIPIENTS/CN=A")),
                ("0C1A001F", &wide("Ana Example")),
                ("5D01001F", &wide("ana@example.org")),
                ("1000001F", &wide("Plain copy")),
                ("10130102", "<p>Read the <b>résumé</b></p>".as_bytes()),
            ],
            // 2026-12-23 00:00:00 UTC
            &[(0x3FDE_0003, 65001), (0x0039_0040, 134_424_576_000_000_000)],
        );
        let mail = parse(&bytes).unwrap();
        assert_eq!(mail.title, "RE: Café budget");
        let sent = DateTime::parse_from_rfc3339("2026-12-23T00:00:00Z")
            .unwrap()
            .with_timezone(&Local)
            .to_rfc2822();
        assert_eq!(
            mail.notes,
            format!("From: ana@example.org\n\nSent: {sent}\n\nRead the **résumé**")
        );
    }

    #[test]
    fn older_text_uses_the_message_code_page() {
        let bytes = sample(
            &[
                ("0037001E", b"\xcf\xf0\xe8\xe2\xe5\xf2"),
                ("0C1A001E", b"Ana"),
                ("1000001E", b"Line one\r\nLine two\0"),
            ],
            &[(0x3FFD_0003, 1251)],
        );
        let mail = parse(&bytes).unwrap();
        assert_eq!(mail.title, "Привет");
        assert_eq!(mail.notes, "From: Ana\n\nLine one\nLine two");
    }

    #[test]
    fn damaged_or_unrelated_files_are_refused() {
        assert!(parse(SIGNATURE).is_err());
        let bytes = sample(&[], &[]);
        assert_eq!(parse(&bytes).unwrap().title, "Email without a subject");
        for end in (0..bytes.len()).step_by(97) {
            let _ = parse(&bytes[..end]);
        }
        let mut other = cfb::CompoundFile::create(Cursor::new(Vec::new())).unwrap();
        other.create_stream("/WordDocument").unwrap();
        other.flush().unwrap();
        assert!(parse(&other.into_inner().into_inner()).is_err());
    }

    #[test]
    fn a_saved_file_is_recognised_by_content() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Review.MSG");
        std::fs::write(&path, sample(&[("0037001F", &wide("Review"))], &[])).unwrap();
        assert_eq!(super::super::read(&path).unwrap().title, "Review");
    }
}
