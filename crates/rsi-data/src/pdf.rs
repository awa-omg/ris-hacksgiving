use lopdf::Document;

use crate::error::DataError;

const FIRST_BASELINE: i64 = 800;
const LINE_SPACING: i64 = 16;
const LEFT_MARGIN: i64 = 56;
const FONT_SIZE: u32 = 11;

pub fn write_pdf(lines: &[String]) -> Result<Vec<u8>, DataError> {
    let content = content_stream(lines)?;
    let mut bodies: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>"
            .to_vec(),
    ];
    let mut stream = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
    stream.extend_from_slice(&content);
    stream.extend_from_slice(b"\nendstream");
    bodies.push(stream);
    bodies.push(
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_vec(),
    );

    let mut pdf = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::with_capacity(bodies.len());
    for (index, body) in bodies.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
        pdf.extend_from_slice(body);
        pdf.extend_from_slice(b"\nendobj\n");
    }
    let xref_offset = pdf.len();
    let object_count = bodies.len() + 1;
    pdf.extend_from_slice(format!("xref\n0 {object_count}\n0000000000 65535 f \n").as_bytes());
    for offset in offsets {
        pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {object_count} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n"
        )
        .as_bytes(),
    );
    Ok(pdf)
}

fn content_stream(lines: &[String]) -> Result<Vec<u8>, DataError> {
    let mut content = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let position = i64::try_from(index).unwrap_or(0);
        let baseline = FIRST_BASELINE - LINE_SPACING * position;
        content.extend_from_slice(
            format!("BT /F1 {FONT_SIZE} Tf {LEFT_MARGIN} {baseline} Td (").as_bytes(),
        );
        content.extend(escape_winansi(line)?);
        content.extend_from_slice(b") Tj ET\n");
    }
    Ok(content)
}

fn escape_winansi(text: &str) -> Result<Vec<u8>, DataError> {
    let mut bytes = Vec::with_capacity(text.len());
    for character in text.chars() {
        let byte = winansi_byte(character).ok_or_else(|| {
            DataError::Pdf(format!("character {character:?} has no WinAnsi encoding"))
        })?;
        if matches!(byte, b'(' | b')' | b'\\') {
            bytes.push(b'\\');
        }
        bytes.push(byte);
    }
    Ok(bytes)
}

fn winansi_byte(character: char) -> Option<u8> {
    match character {
        '€' => Some(0x80),
        ' '..='~' | '\u{a0}'..='\u{ff}' => u8::try_from(u32::from(character)).ok(),
        _ => None,
    }
}

pub fn extract_pdf_text(bytes: &[u8]) -> Result<String, DataError> {
    let document = Document::load_mem(bytes).map_err(|error| DataError::Pdf(error.to_string()))?;
    document
        .extract_text(&[1])
        .map_err(|error| DataError::Pdf(error.to_string()))
}
