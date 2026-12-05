//! Formato binário compacto das linhas, usado no cache e no IPC.
//!
//! Por linha, em little-endian:
//! `lane: u16 | color: u16 | n: u16 | n × (tipo: u8 | lane: u16 | cor: u16)`.
//! Tipo: 0 = Pass, 1 = In, 2 = Out. A interface lê com `DataView`.

use crate::{Row, Segment};

const PASS: u8 = 0;
const IN: u8 = 1;
const OUT: u8 = 2;

pub fn encode_row(row: &Row, out: &mut Vec<u8>) {
    out.extend_from_slice(&row.lane.to_le_bytes());
    out.extend_from_slice(&row.color.to_le_bytes());
    out.extend_from_slice(&(row.segments.len() as u16).to_le_bytes());
    for s in &row.segments {
        let (kind, lane, color) = match *s {
            Segment::Pass { lane, color } => (PASS, lane, color),
            Segment::In { from, color } => (IN, from, color),
            Segment::Out { to, color } => (OUT, to, color),
        };
        out.push(kind);
        out.extend_from_slice(&lane.to_le_bytes());
        out.extend_from_slice(&color.to_le_bytes());
    }
}

pub fn encode_rows<'a>(rows: impl IntoIterator<Item = &'a Row>) -> Vec<u8> {
    let mut out = Vec::new();
    for r in rows {
        encode_row(r, &mut out);
    }
    out
}

#[derive(Debug, PartialEq, Eq)]
pub struct DecodeError;

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("linha do grafo corrompida")
    }
}

impl std::error::Error for DecodeError {}

pub fn decode_rows(mut bytes: &[u8]) -> Result<Vec<Row>, DecodeError> {
    fn u16_at(b: &mut &[u8]) -> Result<u16, DecodeError> {
        let (head, rest) = b.split_first_chunk::<2>().ok_or(DecodeError)?;
        *b = rest;
        Ok(u16::from_le_bytes(*head))
    }
    let mut rows = Vec::new();
    while !bytes.is_empty() {
        let lane = u16_at(&mut bytes)?;
        let color = u16_at(&mut bytes)?;
        let n = u16_at(&mut bytes)?;
        let mut segments = Vec::with_capacity(n as usize);
        for _ in 0..n {
            let (&kind, rest) = bytes.split_first().ok_or(DecodeError)?;
            bytes = rest;
            let l = u16_at(&mut bytes)?;
            let c = u16_at(&mut bytes)?;
            segments.push(match kind {
                PASS => Segment::Pass { lane: l, color: c },
                IN => Segment::In { from: l, color: c },
                OUT => Segment::Out { to: l, color: c },
                _ => return Err(DecodeError),
            });
        }
        rows.push(Row {
            lane,
            color,
            segments,
        });
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout;

    #[test]
    fn round_trip() {
        let rows = layout([
            ("m", &["c", "f"][..]),
            ("f", &["b"][..]),
            ("c", &["b"][..]),
            ("b", &[][..]),
        ]);
        let bytes = encode_rows(&rows);
        assert_eq!(decode_rows(&bytes).unwrap(), rows);
    }

    #[test]
    fn truncated_input_is_an_error() {
        let rows = layout([("a", &[][..])]);
        let bytes = encode_rows(&rows);
        assert_eq!(decode_rows(&bytes[..bytes.len() - 1]), Err(DecodeError));
        assert_eq!(
            decode_rows(&[0, 0, 0, 0, 1, 0, 9, 0, 0, 0, 0]),
            Err(DecodeError)
        );
    }
}
