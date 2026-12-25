use std::io::Write;

use zip::write::SimpleFileOptions;

use super::*;

fn archive(parts: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, body) in parts {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(body).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn read(name: &str, bytes: &[u8]) -> Result<String, String> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(name);
    std::fs::write(&path, bytes).unwrap();
    extract(&path, Kind::of(&path).unwrap())
}

/// A one-page PDF showing `text`, or nothing.
fn pdf(text: &str) -> Vec<u8> {
    let content = if text.is_empty() {
        String::new()
    } else {
        format!("BT /F1 12 Tf 72 700 Td ({text}) Tj ET")
    };
    let objects = [
        "<</Type/Catalog/Pages 2 0 R>>".to_string(),
        "<</Type/Pages/Kids[3 0 R]/Count 1>>".to_string(),
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Contents 4 0 R/Resources<</Font<</F1 5 0 R>>>>>>".to_string(),
        format!("<</Length {}>>\nstream\n{content}\nendstream", content.len()),
        "<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>".to_string(),
    ];
    let mut out = "%PDF-1.4\n".to_string();
    let mut offsets = Vec::new();
    for (n, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.push_str(&format!("{} 0 obj\n{body}\nendobj\n", n + 1));
    }
    let xref = out.len();
    out.push_str(&format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1));
    for offset in offsets {
        out.push_str(&format!("{offset:010} 00000 n \n"));
    }
    out.push_str(&format!("trailer\n<</Size {}/Root 1 0 R>>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1));
    out.into_bytes()
}

#[test]
fn word_text_keeps_paragraphs_tables_and_entities() {
    let body = br#"<w:document><w:body><w:p><w:r><w:t>Fee: 40 &amp; tax &#x20AC;</w:t></w:r></w:p>
        <w:tbl><w:tr><w:tc><w:p><w:r><w:t>a</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>b</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
        <w:p><w:r><w:delText>gone</w:delText><w:t>end</w:t></w:r></w:p></w:body></w:document>"#;
    let text = read("a.docx", &archive(&[("word/document.xml", body)])).unwrap();
    assert!(text.starts_with("Fee: 40 & tax €\n"), "{text:?}");
    assert!(text.contains("a \tb"), "{text:?}");
    assert!(text.ends_with("end") && !text.contains("gone"), "{text:?}");
}

#[test]
fn a_workbook_reads_by_sheet_row_and_column() {
    let bytes = archive(&[
        ("xl/workbook.xml", br#"<workbook><sheets><sheet name="Costs" r:id="r1"/></sheets></workbook>"#),
        ("xl/_rels/workbook.xml.rels", br#"<Relationships><Relationship Id="r1" Target="worksheets/sheet1.xml"/></Relationships>"#),
        ("xl/sharedStrings.xml", br#"<sst><si><t>Rent</t></si></sst>"#),
        ("xl/worksheets/sheet1.xml", br#"<worksheet><sheetData><row r="3"><c r="A3" t="s"><v>0</v></c><c r="C3"><v>950</v></c></row></sheetData></worksheet>"#),
    ]);
    assert_eq!(read("a.xlsx", &bytes).unwrap(), "--- Sheet: Costs ---\n3: Rent\t\t950");
}

#[test]
fn slides_and_open_documents_and_rtf_read() {
    let slide = br#"<p:sld><a:p><a:r><a:t>Roadmap</a:t></a:r></a:p></p:sld>"#;
    let text = read("a.pptx", &archive(&[("ppt/slides/slide1.xml", slide)])).unwrap();
    assert_eq!(text, "--- Slide 1 ---\nRoadmap");
    let content = br#"<office:body><text:h>Title</text:h><text:p>one<text:s text:c="2"/>two</text:p></office:body>"#;
    assert_eq!(read("a.odt", &archive(&[("content.xml", content)])).unwrap(), "Title\none  two");
    let rtf = br"{\rtf1{\fonttbl{\f0 Arial;}}{\*\generator x;}\f0 Caf\'e9 \u8364?5\par done}";
    assert_eq!(read("a.rtf", rtf).unwrap(), "Café €5\ndone");
}

#[test]
fn a_pdf_reads_and_a_scan_says_so() {
    let text = read("a.pdf", &pdf("Gate C9 at 06:45")).unwrap();
    assert!(text.contains("--- Page 1 of 1 ---") && text.contains("Gate C9 at 06:45"), "{text:?}");
    let why = read("scan.pdf", &pdf("")).unwrap_err();
    assert!(why.contains("no text layer"), "{why}");
}

#[test]
fn damaged_files_are_refused_not_crashed_on() {
    for name in ["a.pdf", "a.docx", "a.xlsx", "a.pptx", "a.odt", "a.rtf"] {
        for bytes in [&b"garbage"[..], b"%PDF-1.7\n1 0 obj\n<<", b"PK\x03\x04broken", b""] {
            assert!(read(name, bytes).is_err(), "{name}");
        }
    }
    let mut cut = pdf("x");
    cut.truncate(cut.len() / 2);
    assert!(read("cut.pdf", &cut).is_err());
    assert!(read("a.docx", &archive(&[("other.xml", b"<a/>")])).is_err());
}

#[test]
fn bombs_are_bounded() {
    let zeros = vec![b' '; (MAX_UNPACKED_BYTES + 1) as usize];
    let why = read("a.docx", &archive(&[("word/document.xml", &zeros)])).unwrap_err();
    assert!(why.contains("unpacks to more than"), "{why}");
    let deep = "<a>".repeat(100_000);
    let why = read("a.docx", &archive(&[("word/document.xml", deep.as_bytes())])).unwrap_err();
    assert!(why.contains("nested too deeply"), "{why}");
    let why = read("a.rtf", format!("{{\\rtf1{}", "{".repeat(100_000)).as_bytes()).unwrap_err();
    assert!(why.contains("nested too deeply"), "{why}");
}

#[test]
fn custom_and_external_entities_are_not_resolved() {
    let body = br#"<?xml version="1.0"?><!DOCTYPE d [<!ENTITY x SYSTEM "file:///etc/hostname">]>
        <w:document><w:p><w:r><w:t>a&x;b</w:t></w:r></w:p></w:document>"#;
    assert_eq!(read("a.docx", &archive(&[("word/document.xml", body)])).unwrap(), "ab");
}

#[test]
fn long_lines_wrap_and_long_documents_are_cut() {
    let long = "word ".repeat(1_000);
    let rtf = format!("{{\\rtf1 {long}}}");
    let text = read("a.rtf", rtf.as_bytes()).unwrap();
    assert!(text.lines().all(|line| line.chars().count() <= WRAP_CHARS));
    assert_eq!(text.split_whitespace().count(), 1_000);
    let huge = format!("{{\\rtf1 {}}}", "word\\par ".repeat(1_200_000));
    let text = read("b.rtf", huge.as_bytes()).unwrap();
    assert!(text.ends_with("the rest was left out.]"));
    assert!(text.len() < MAX_TEXT_BYTES + 100);
}
