use std::io::Read;
use std::num::NonZeroUsize;
use std::sync::mpsc::{channel, Sender};
use std::thread;

use bzip2_rs::{ParallelDecoderReader, ThreadPool};

// 300_000 bytes of "aaaabbbb..." repeated, compressed at block size 100k: four
// blocks of 79_988, 79_988, 79_988 and 60_036 bytes. The second block starts at
// bit 359 of the compressed stream, which is byte 44 bit 7.
const MIDDLE_BLOCK: &[u8] = &[
    66, 90, 104, 49, 49, 65, 89, 38, 83, 89, 206, 172, 8, 21, 0, 117, 44, 65, 0, 64, 0, 48, 0, 32,
    0, 80, 102, 2, 148, 211, 42, 10, 140, 85, 5, 70, 170, 10, 140, 146, 36, 174, 84, 21, 30, 98,
    130, 178, 76, 166, 178, 185, 97, 77, 12, 1, 95, 130, 130, 0, 128, 0, 96, 0, 64, 0, 160, 204, 9,
    170, 105, 130, 168, 86, 168, 85, 10, 208, 170, 21, 145, 41, 35, 130, 168, 87, 152, 160, 172,
    147, 41, 172, 231, 86, 4, 10, 128, 58, 150, 32, 128, 32, 0, 24, 0, 16, 0, 40, 51, 1, 74, 105,
    149, 5, 70, 42, 130, 163, 85, 5, 70, 73, 18, 87, 42, 10, 143, 49, 65, 89, 38, 83, 89, 102, 201,
    151, 105, 0, 131, 234, 65, 0, 64, 0, 48, 0, 32, 0, 80, 102, 4, 213, 52, 202, 146, 70, 170, 164,
    145, 170, 146, 70, 40, 4, 185, 82, 72, 241, 119, 36, 83, 133, 9, 15, 195, 53, 223, 80,
];

// The same pattern, 240_000 bytes: four blocks, the last one 36 bytes long.
const LAST_BLOCK: &[u8] = &[
    66, 90, 104, 49, 49, 65, 89, 38, 83, 89, 206, 172, 8, 21, 0, 117, 44, 65, 0, 64, 0, 48, 0, 32,
    0, 80, 102, 2, 148, 211, 42, 10, 140, 85, 5, 70, 170, 10, 140, 146, 36, 174, 84, 21, 30, 98,
    130, 178, 76, 166, 178, 185, 97, 77, 12, 1, 95, 130, 130, 0, 128, 0, 96, 0, 64, 0, 160, 204, 9,
    170, 105, 130, 168, 86, 168, 85, 10, 208, 170, 21, 145, 41, 35, 130, 168, 87, 152, 160, 172,
    147, 41, 172, 231, 86, 4, 10, 128, 58, 150, 32, 128, 32, 0, 24, 0, 16, 0, 40, 51, 1, 74, 105,
    149, 5, 70, 42, 130, 163, 85, 5, 70, 73, 18, 87, 42, 10, 143, 49, 65, 89, 38, 83, 89, 132, 122,
    82, 135, 0, 0, 20, 65, 0, 64, 0, 48, 0, 32, 0, 48, 204, 5, 41, 166, 152, 49, 170, 233, 226,
    238, 72, 167, 10, 18, 3, 208, 19, 3, 96,
];

struct FourThreadPool {
    tx: Sender<Box<dyn FnOnce() + Send>>,
}

impl FourThreadPool {
    fn new() -> Self {
        let (tx, rx) = channel::<Box<dyn FnOnce() + Send>>();
        let rx = std::sync::Arc::new(std::sync::Mutex::new(rx));
        for _ in 0..4 {
            let rx = rx.clone();
            thread::spawn(move || loop {
                let job = rx.lock().unwrap().recv();
                match job {
                    Ok(job) => job(),
                    Err(_) => break,
                }
            });
        }
        FourThreadPool { tx }
    }
}

impl ThreadPool for FourThreadPool {
    fn spawn<F>(&self, func: F)
    where
        F: FnOnce() + Send + 'static,
    {
        let _ = self.tx.send(Box::new(func));
    }

    fn max_threads(&self) -> NonZeroUsize {
        NonZeroUsize::new(4).unwrap()
    }
}

fn decode(compressed: &[u8]) -> Vec<u8> {
    let mut reader = ParallelDecoderReader::new(compressed, FourThreadPool::new(), 1024 * 1024);
    let mut out = Vec::new();
    reader.read_to_end(&mut out).unwrap();
    out
}

fn expected(len: u32) -> Vec<u8> {
    (0..len)
        .map(|i| if (i / 4) % 2 == 0 { b'a' } else { b'b' })
        .collect()
}

#[test]
fn middle_block_is_decoded_once() {
    let out = decode(MIDDLE_BLOCK);

    assert_eq!(out.len(), 300_000, "wrong output length");
    assert_eq!(out, expected(300_000), "wrong output bytes");
}

#[test]
fn last_block_is_decoded_once() {
    let out = decode(LAST_BLOCK);

    assert_eq!(out.len(), 240_000, "wrong output length");
    assert_eq!(out, expected(240_000), "wrong output bytes");
}
