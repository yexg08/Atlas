//! trozos de H.264 y HEVC (de los codificadores de Windows a lo que pide un MP4)

/// los trozos de un fotograma con marcas de inicio
pub fn split(data: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut at = 0;
    while at + 3 <= data.len() {
        if data[at..at + 3] == [0, 0, 1] {
            starts.push(at);
            at += 3;
        } else {
            at += 1;
        }
    }
    let mut parts = Vec::with_capacity(starts.len());
    for (index, start) in starts.iter().enumerate() {
        let end = starts.get(index + 1).copied().unwrap_or(data.len());
        let mut part = &data[start + 3..end];
        // el cero de mas pertenece a la marca siguiente
        while part.last() == Some(&0) {
            part = &part[..part.len() - 1];
        }
        if !part.is_empty() {
            parts.push(part);
        }
    }
    parts
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    H264,
    Hevc,
}

impl Codec {
    fn kind(self, part: &[u8]) -> u8 {
        match self {
            Self::H264 => part[0] & 0x1F,
            Self::Hevc => (part[0] >> 1) & 0x3F,
        }
    }
}

/// un fotograma listo para el MP4 y los datos de cabecera que traia
#[derive(Debug, Default, PartialEq)]
pub struct Picture {
    pub data: Vec<u8>,
    pub key: bool,
    pub vps: Option<Vec<u8>>,
    pub sps: Option<Vec<u8>>,
    pub pps: Option<Vec<u8>>,
}

pub fn picture(codec: Codec, frame: &[u8]) -> Picture {
    let mut picture = Picture { data: Vec::with_capacity(frame.len() + 16), ..Picture::default() };
    for part in split(frame) {
        match (codec, codec.kind(part)) {
            (Codec::H264, 7) | (Codec::Hevc, 33) => picture.sps = Some(part.to_vec()),
            (Codec::H264, 8) | (Codec::Hevc, 34) => picture.pps = Some(part.to_vec()),
            (Codec::Hevc, 32) => picture.vps = Some(part.to_vec()),
            // separadores que el MP4 no necesita
            (Codec::H264, 9) | (Codec::Hevc, 35) => {}
            (_, kind) => {
                picture.key |= match codec {
                    Codec::H264 => kind == 5,
                    Codec::Hevc => (16..=21).contains(&kind),
                };
                picture.data.extend_from_slice(&(part.len() as u32).to_be_bytes());
                picture.data.extend_from_slice(part);
            }
        }
    }
    picture
}

/// la caja `avcC`
pub fn avc_config(sps: &[u8], pps: &[u8]) -> Vec<u8> {
    let mut out = vec![1, sps.get(1).copied().unwrap_or(100), sps.get(2).copied().unwrap_or(0), sps.get(3).copied().unwrap_or(40), 0xFF, 0xE1];
    out.extend_from_slice(&(sps.len() as u16).to_be_bytes());
    out.extend_from_slice(sps);
    out.push(1);
    out.extend_from_slice(&(pps.len() as u16).to_be_bytes());
    out.extend_from_slice(pps);
    if matches!(sps.get(1), Some(100 | 110 | 122 | 144)) {
        // color 4 2 0 de ocho bits
        out.extend_from_slice(&[0xFD, 0xF8, 0xF8, 0]);
    }
    out
}

/// la caja `hvcC`
pub fn hevc_config(vps: &[u8], sps: &[u8], pps: &[u8]) -> Vec<u8> {
    // el perfil esta al principio del sps sin los bytes de proteccion
    let mut plain = Vec::with_capacity(sps.len());
    let mut zeros = 0;
    for &byte in sps {
        if zeros >= 2 && byte == 3 {
            zeros = 0;
            continue;
        }
        zeros = if byte == 0 { zeros + 1 } else { 0 };
        plain.push(byte);
    }
    plain.resize(plain.len().max(15), 0);
    let mut out = vec![1];
    out.extend_from_slice(&plain[3..15]);
    // sin division espacial ni paralelismo declarado y color 4 2 0 de ocho bits con largos de cuatro bytes
    out.extend_from_slice(&[0xF0, 0, 0xFC, 0xFD, 0xF8, 0xF8, 0, 0, 0x0F, 3]);
    for (kind, part) in [(32_u8, vps), (33, sps), (34, pps)] {
        out.push(0x80 | kind);
        out.extend_from_slice(&1_u16.to_be_bytes());
        out.extend_from_slice(&(part.len() as u16).to_be_bytes());
        out.extend_from_slice(part);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_become_lengths_and_headers_are_set_aside() {
        let frame = [0, 0, 0, 1, 0x09, 0xF0, 0, 0, 0, 1, 0x67, 100, 0, 40, 9, 0, 0, 0, 1, 0x68, 1, 2, 0, 0, 1, 0x65, 7, 8, 9];
        let picture = picture(Codec::H264, &frame);
        assert!(picture.key);
        assert_eq!(picture.data, [0, 0, 0, 4, 0x65, 7, 8, 9]);
        assert_eq!(picture.sps.as_deref(), Some(&[0x67, 100, 0, 40, 9][..]));
        assert_eq!(picture.pps.as_deref(), Some(&[0x68, 1, 2][..]));
        let config = avc_config(&[0x67, 100, 0, 40, 9], &[0x68, 1, 2]);
        assert_eq!(&config[..8], &[1, 100, 0, 40, 0xFF, 0xE1, 0, 5]);
        assert!(split(&[]).is_empty() && split(&[0, 0, 1]).is_empty());
    }

    #[test]
    fn hevc_key_frames_are_recognised() {
        let frame = [0, 0, 1, 32 << 1, 1, 5, 0, 0, 1, 33 << 1, 1, 6, 0, 0, 1, 34 << 1, 1, 7, 0, 0, 1, 19 << 1, 1, 8];
        let picture = picture(Codec::Hevc, &frame);
        assert!(picture.key && picture.vps.is_some() && picture.sps.is_some() && picture.pps.is_some());
        assert_eq!(picture.data, [0, 0, 0, 3, 38, 1, 8]);
        assert_eq!(hevc_config(&[1], &[2; 20], &[3]).len(), 23 + 6 + 25 + 6);
    }
}
