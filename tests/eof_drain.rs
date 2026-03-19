//! Test that demonstrates the EOF draining issue.
//!
//! When decompressing a bzip2 stream, after all compressed bytes have been
//! written and an empty write signals end-of-input, the decoder may require
//! multiple write(empty) + read cycles to fully drain remaining decompressed
//! data. A naive single read() after the empty write will miss trailing data.

use bzip2_rs::decoder::{Decoder, ReadState};

/// Compress data with the `bzip2` crate (libbz2), then decompress with
/// bzip2-rs and verify all bytes are recovered.
fn roundtrip(data: &[u8], chunk_size: usize) -> Vec<u8> {
    use std::io::Write;

    // Compress with libbz2
    let mut encoder = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::best());
    encoder.write_all(data).unwrap();
    let compressed = encoder.finish().unwrap();

    // Decompress with bzip2-rs, feeding in fixed-size chunks
    let mut decoder = Decoder::new();
    let mut output = Vec::new();
    let mut buf = [0u8; 65536];
    let mut pos = 0;

    loop {
        if pos < compressed.len() {
            let end = (pos + chunk_size).min(compressed.len());
            decoder.write(&compressed[pos..end]);
            pos = end;
        } else {
            // Signal end of input
            decoder.write(&[]);
        }

        loop {
            match decoder.read(&mut buf).unwrap() {
                ReadState::NeedsWrite => {
                    if pos >= compressed.len() {
                        // Must write empty again to nudge decoder toward EOF
                        decoder.write(&[]);
                    }
                    break;
                }
                ReadState::Read(n) => {
                    output.extend_from_slice(&buf[..n]);
                }
                ReadState::Eof => {
                    return output;
                }
            }
        }
    }
}

/// A simpler (but buggy) approach that only writes empty once and breaks
/// on the first NeedsWrite after EOF — this loses trailing data.
fn roundtrip_naive(data: &[u8], chunk_size: usize) -> Vec<u8> {
    use std::io::Write;

    let mut encoder = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::best());
    encoder.write_all(data).unwrap();
    let compressed = encoder.finish().unwrap();

    let mut decoder = Decoder::new();
    let mut output = Vec::new();
    let mut buf = [0u8; 65536];
    let mut pos = 0;

    loop {
        if pos < compressed.len() {
            let end = (pos + chunk_size).min(compressed.len());
            decoder.write(&compressed[pos..end]);
            pos = end;
        } else {
            decoder.write(&[]);
        }

        loop {
            match decoder.read(&mut buf).unwrap() {
                ReadState::NeedsWrite => break,
                ReadState::Read(n) => {
                    output.extend_from_slice(&buf[..n]);
                }
                ReadState::Eof => return output,
            }
        }

        // Naive: if we've written everything and got NeedsWrite, assume done
        if pos >= compressed.len() {
            break;
        }
    }
    output
}

#[test]
fn eof_drain_small_data() {
    let data = b"Hello, World!\n".repeat(1000);
    let result = roundtrip(&data, 1024);
    assert_eq!(result, data, "small data roundtrip failed");
}

#[test]
fn eof_drain_large_data() {
    // 5MB of varied data — forces multiple bzip2 blocks
    let mut data = Vec::with_capacity(5_000_000);
    for i in 0..5_000_000u32 {
        data.push((i.wrapping_mul(7) ^ i.wrapping_mul(13)) as u8);
    }
    let result = roundtrip(&data, 65536);
    assert_eq!(result.len(), data.len(), "large data length mismatch");
    assert_eq!(result, data, "large data roundtrip failed");
}

#[test]
fn eof_drain_tsv_like_data() {
    // Simulate Wikipedia TSV dump data (tab-separated, many columns)
    let mut data = String::new();
    for i in 0..50_000 {
        let fields: Vec<String> = (0..20).map(|j| format!("field{}_{}", j, i * 7 + j)).collect();
        data.push_str(&fields.join("\t"));
        data.push('\n');
    }
    let result = roundtrip(data.as_bytes(), 65536);
    assert_eq!(result.len(), data.len(),
        "TSV data length mismatch: got {} expected {}", result.len(), data.len());
    assert_eq!(result, data.as_bytes(), "TSV data roundtrip failed");
}

#[test]
fn naive_approach_loses_data() {
    // This test documents that the naive single-empty-write approach
    // loses trailing decompressed data
    let data = b"Test data for EOF drain\n".repeat(10_000);
    let naive_result = roundtrip_naive(&data, 65536);
    let correct_result = roundtrip(&data, 65536);

    assert_eq!(correct_result, data, "correct approach should match");
    // The naive approach may lose data (this documents the issue)
    if naive_result.len() < data.len() {
        eprintln!(
            "naive approach lost {} bytes ({:.1}% of data)",
            data.len() - naive_result.len(),
            (data.len() - naive_result.len()) as f64 / data.len() as f64 * 100.0
        );
    }
}

#[test]
fn various_chunk_sizes() {
    let data = b"Chunk size test data line\n".repeat(5000);
    for chunk_size in [100, 1024, 4096, 65536, 1_000_000] {
        let result = roundtrip(&data, chunk_size);
        assert_eq!(result, data,
            "roundtrip failed with chunk_size={}", chunk_size);
    }
}
