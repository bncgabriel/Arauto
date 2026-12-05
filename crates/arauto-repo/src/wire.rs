//! Formato binário de uma janela do grafo para o IPC. Little-endian.
//! O decodificador espelho fica em `ui/src/app/core/graph/graph-wire.ts`.
//!
//! ```text
//! u32 start | u32 total | u16 max_width | u32 count
//! count × linha:
//!   u8 id_len | id
//!   linha do grafo (arauto_graph::encoding)
//!   i64 author_time
//!   str summary | str author_name | str author_email
//!   u16 n_refs | n_refs × str
//! str = u32 tamanho em bytes | UTF-8
//! ```

use crate::WindowRow;

fn put_str(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as u32).to_le_bytes());
    out.extend_from_slice(s.as_bytes());
}

pub fn encode_window(start: usize, total: usize, max_width: usize, rows: &[WindowRow]) -> Vec<u8> {
    let mut out = Vec::with_capacity(16 + rows.len() * 160);
    out.extend_from_slice(&(start as u32).to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(max_width.min(u16::MAX as usize) as u16).to_le_bytes());
    out.extend_from_slice(&(rows.len() as u32).to_le_bytes());
    for r in rows {
        let id = r.id.as_bytes();
        out.push(id.len() as u8);
        out.extend_from_slice(id);
        arauto_graph::encoding::encode_row(&r.row, &mut out);
        out.extend_from_slice(&r.author_time.to_le_bytes());
        put_str(&mut out, &r.summary);
        put_str(&mut out, &r.author_name);
        put_str(&mut out, &r.author_email);
        out.extend_from_slice(&(r.refs.len() as u16).to_le_bytes());
        for name in &r.refs {
            put_str(&mut out, name);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use arauto_graph::{Row, Segment};

    /// Exemplo fixo usado também pelo teste do decodificador TypeScript, que
    /// compara contra este mesmo hex.
    #[test]
    fn golden_bytes() {
        let row = WindowRow {
            id: gix::ObjectId::from_hex(b"0102030405060708090a0b0c0d0e0f1011121314").unwrap(),
            row: Row {
                lane: 1,
                color: 2,
                segments: vec![Segment::Out { to: 1, color: 2 }],
            },
            summary: "olá".into(),
            author_name: "Ana".into(),
            author_email: "ana@exemplo.org".into(),
            author_time: 1_700_000_000,
            refs: vec!["main".into()],
        };
        let hex: String = encode_window(5, 9, 3, &[row])
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(
            hex,
            concat!(
                "05000000",
                "09000000",
                "0300",
                "01000000",
                "14",
                "0102030405060708090a0b0c0d0e0f1011121314",
                "0100",
                "0200",
                "0100",
                "02",
                "0100",
                "0200",
                "00f1536500000000",
                "04000000",
                "6f6cc3a1",
                "03000000",
                "416e61",
                "0f000000",
                "616e61406578656d706c6f2e6f7267",
                "0100",
                "04000000",
                "6d61696e",
            )
        );
    }
}
