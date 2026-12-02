//! Files that the harness builds when it sends a request.
//!
//! A scenario that uploads a file of ten megabytes cannot hold the bytes. It names a generator
//! instead. The bytes depend on the descriptor alone, so the oracle and the Rust server receive
//! the same file on every run.

use anyhow::{Result, bail};
use flate2::Crc;
use serde::{Deserialize, Serialize};

/// A cap that stops a typo in a scenario from asking for all the memory of the machine.
const MAX_SIZE: usize = 256 * 1024 * 1024;

const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

/// One pixel of 8-bit RGB. The size of a generated picture is the size of the file, not of the
/// image, so the image stays this small and a private chunk carries the rest.
const PNG_HEADER: [u8; 13] = [0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0, 0, 0];

/// The zlib stream of one scan line: a filter byte and three bytes of black.
const PNG_PIXEL: [u8; 12] = [
    0x78, 0x9c, 0x63, 0x60, 0x60, 0x60, 0x00, 0x00, 0x00, 0x04, 0x00, 0x01,
];

/// A private chunk that a reader may skip: lower case first letter (ancillary), lower case second
/// letter (private), upper case third letter (reserved bit clear), lower case fourth letter (safe
/// to copy).
const PNG_FILLER: [u8; 4] = *b"aiIa";

/// The bytes of a chunk without its data: length, kind and CRC.
const PNG_CHUNK_COST: usize = 12;

/// The smallest picture: signature, four chunks (header, filler, pixel, end) and the data of the
/// header and the pixel. The filler chunk has no data at this size.
const PNG_MIN_SIZE: usize = 8 + 4 * PNG_CHUNK_COST + PNG_HEADER.len() + PNG_PIXEL.len();

/// What to build for a file part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Generate {
    /// A valid PNG of exactly `size` bytes. The magic number and every chunk checksum are right,
    /// so a reader that checks structure accepts it, and one that decodes pixels gets one.
    Png { size: usize },
    /// `size` bytes of one value. Without a signature, so no reader takes it for a picture.
    Bytes {
        size: usize,
        #[serde(default)]
        fill: u8,
    },
}

impl Generate {
    /// The file contents.
    ///
    /// # Errors
    /// When `size` is over the cap, or too small for a PNG.
    pub fn build(self) -> Result<Vec<u8>> {
        match self {
            Self::Png { size } => png(size),
            Self::Bytes { size, fill } => {
                check_cap(size)?;
                Ok(vec![fill; size])
            }
        }
    }
}

fn check_cap(size: usize) -> Result<()> {
    if size > MAX_SIZE {
        bail!("a generated file of {size} bytes is over the cap of {MAX_SIZE} bytes");
    }
    Ok(())
}

fn png(size: usize) -> Result<Vec<u8>> {
    check_cap(size)?;
    if size < PNG_MIN_SIZE {
        bail!("a generated PNG needs at least {PNG_MIN_SIZE} bytes, not {size}");
    }
    let filler = size - PNG_MIN_SIZE;
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(&PNG_SIGNATURE);
    chunk(&mut out, *b"IHDR", &PNG_HEADER)?;
    chunk(&mut out, PNG_FILLER, &vec![0; filler])?;
    chunk(&mut out, *b"IDAT", &PNG_PIXEL)?;
    chunk(&mut out, *b"IEND", &[])?;
    Ok(out)
}

fn chunk(out: &mut Vec<u8>, kind: [u8; 4], data: &[u8]) -> Result<()> {
    let length = u32::try_from(data.len())?;
    out.extend_from_slice(&length.to_be_bytes());
    out.extend_from_slice(&kind);
    out.extend_from_slice(data);
    let mut crc = Crc::new();
    crc.update(&kind);
    crc.update(data);
    out.extend_from_slice(&crc.sum().to_be_bytes());
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Read as _;

    use super::*;

    struct Chunk {
        kind: [u8; 4],
        data: Vec<u8>,
    }

    /// Reads a PNG the strict way: the signature, then chunks whose lengths and checksums hold
    /// up to the last byte.
    fn chunks(file: &[u8]) -> Vec<Chunk> {
        assert_eq!(&file[..8], &PNG_SIGNATURE, "signature");
        let mut at = 8;
        let mut list = Vec::new();
        while at < file.len() {
            let length = u32::from_be_bytes(file[at..at + 4].try_into().expect("four bytes"));
            let length = usize::try_from(length).expect("length fits");
            let kind: [u8; 4] = file[at + 4..at + 8].try_into().expect("four bytes");
            let data = file[at + 8..at + 8 + length].to_vec();
            let stored = u32::from_be_bytes(
                file[at + 8 + length..at + 12 + length]
                    .try_into()
                    .expect("four bytes"),
            );
            let mut crc = Crc::new();
            crc.update(&kind);
            crc.update(&data);
            assert_eq!(
                crc.sum(),
                stored,
                "checksum of {}",
                String::from_utf8_lossy(&kind)
            );
            at += 12 + length;
            list.push(Chunk { kind, data });
        }
        assert_eq!(at, file.len(), "no byte after the last chunk");
        list
    }

    #[test]
    fn a_png_has_exactly_the_size_asked_for() {
        let sizes = [
            PNG_MIN_SIZE,
            PNG_MIN_SIZE + 1,
            100,
            4096,
            1_048_576,
            10 * 1024 * 1024 + 1,
        ];
        for size in sizes {
            let file = Generate::Png { size }.build().expect("build");
            assert_eq!(file.len(), size, "size {size}");
            let kinds: Vec<_> = chunks(&file)
                .iter()
                .map(|c| String::from_utf8_lossy(&c.kind).into_owned())
                .collect();
            assert_eq!(kinds, ["IHDR", "aiIa", "IDAT", "IEND"], "size {size}");
        }
    }

    #[test]
    fn the_picture_inside_decodes_to_one_black_pixel() {
        let file = Generate::Png { size: 500 }.build().expect("build");
        let list = chunks(&file);
        assert_eq!(list[0].data, PNG_HEADER);
        let mut pixels = Vec::new();
        flate2::read::ZlibDecoder::new(list[2].data.as_slice())
            .read_to_end(&mut pixels)
            .expect("zlib stream");
        assert_eq!(pixels, [0, 0, 0, 0]);
        assert!(list[3].data.is_empty(), "IEND has no data");
    }

    #[test]
    fn a_png_is_the_same_on_every_run() {
        let a = Generate::Png { size: 3000 }.build().expect("first");
        let b = Generate::Png { size: 3000 }.build().expect("second");
        assert_eq!(a, b);
    }

    #[test]
    fn a_png_of_the_size_limit_keeps_the_hash_that_the_goldens_record() {
        // `tasks_write_submit_images` records the first 16 hex digits of the SHA-256 that the
        // oracle computed for this file. A change of the bytes would break that golden.
        use sha2::{Digest as _, Sha256};
        let file = Generate::Png {
            size: 10 * 1024 * 1024,
        }
        .build()
        .expect("build");
        let hex: String = Sha256::digest(&file)
            .iter()
            .take(8)
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(hex, "0c4e53f7df51157b");
    }

    #[test]
    fn a_png_below_the_minimum_is_refused() {
        for size in [0, 1, PNG_MIN_SIZE - 1] {
            let err = Generate::Png { size }.build().expect_err("too small");
            assert!(
                err.to_string().contains(&PNG_MIN_SIZE.to_string()),
                "{size}: {err}"
            );
        }
    }

    #[test]
    fn bytes_repeat_one_value() {
        let file = Generate::Bytes { size: 5, fill: 7 }.build().expect("build");
        assert_eq!(file, [7; 5]);
        assert!(
            Generate::Bytes { size: 0, fill: 1 }
                .build()
                .expect("empty")
                .is_empty()
        );
    }

    #[test]
    fn a_size_over_the_cap_is_refused() {
        // The literal pins the cap, so a change of the constant is a decision and not an accident.
        const CAP: usize = 256 * 1024 * 1024;
        assert!(check_cap(CAP).is_ok());
        let over = CAP + 1;
        assert!(Generate::Png { size: over }.build().is_err());
        assert!(
            Generate::Bytes {
                size: over,
                fill: 0
            }
            .build()
            .is_err()
        );
    }

    #[test]
    fn the_descriptor_reads_from_json() {
        let png: Generate = serde_json::from_str(r#"{"kind": "png", "size": 90}"#).expect("png");
        assert_eq!(png, Generate::Png { size: 90 });
        let bytes: Generate =
            serde_json::from_str(r#"{"kind": "bytes", "size": 3}"#).expect("bytes");
        assert_eq!(bytes, Generate::Bytes { size: 3, fill: 0 });
        for bad in [
            r#"{"kind": "gif", "size": 3}"#,
            r#"{"kind": "png"}"#,
            r#"{"kind": "png", "size": 90, "colour": "red"}"#,
        ] {
            assert!(serde_json::from_str::<Generate>(bad).is_err(), "{bad}");
        }
    }
}
