// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

//! Output does not depend on `--threads`: in Default, and in Max given time
//! to finish. Each run is its own process, as the limit holds for the whole
//! process. A limit at or above the machine's cores runs as no limit.
//!
//! Max would take hours on a debug build, so its test is opt-in:
//! `cargo test --release --test threads -- --ignored`.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

static DIRECTORY_COUNTER: AtomicU64 = AtomicU64::new(0);

/// The limits compared with a run without one.
const LIMITS: [&str; 4] = ["1", "2", "4", "8"];

/// The longest timeout Columbo takes: far beyond what these inputs need, even
/// on a debug build, so no Max route or slice is cut short.
const MAX_TIMEOUT: &str = "4000";

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        for _ in 0..128 {
            let sequence = DIRECTORY_COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("columbo-threads-{}-{sequence}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("could not create test directory: {error}"),
            }
        }
        panic!("could not create a unique test directory");
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Optimize `input` once per limit and check that every output matches the
/// unlimited one, which must save something so that the runs did work.
fn assert_same_output_at_every_limit(name: &str, input: &[u8], mode: &[&str]) {
    let directory = TestDirectory::new();
    let source = directory.0.join(name);
    fs::write(&source, input).unwrap();
    let run = |limit: Option<&str>| {
        let output = directory
            .0
            .join(format!("{}-{name}", limit.unwrap_or("all")));
        let mut command = Command::new(env!("CARGO_BIN_EXE_columbo"));
        command.args(mode).arg("--out").arg(&output);
        if let Some(limit) = limit {
            command.args(["--threads", limit]);
        }
        let result = command.arg(&source).output().unwrap();
        assert!(
            result.status.success(),
            "{name} {mode:?} --threads {limit:?}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        fs::read(&output).unwrap()
    };
    let unlimited = run(None);
    assert!(
        unlimited.len() < input.len(),
        "{name} {mode:?} saved nothing"
    );
    for limit in LIMITS {
        assert!(
            run(Some(limit)) == unlimited,
            "{name} {mode:?}: --threads {limit} changed the output"
        );
    }
}

/// The inputs, each image or member `length` bytes: a PNG, an APNG of three
/// images, a GZIP of three members and a ZIP of eight equal members, which
/// take the image and member workers, and a ZIP of one large member and three
/// small ones, whose workers end early and leave their cores to its pool.
fn inputs(length: usize) -> Vec<(&'static str, Vec<u8>)> {
    let text = |seed| sample_text(seed, length);
    let texts = |seeds: std::ops::Range<u32>| seeds.map(text).collect::<Vec<_>>();
    let mut uneven = texts(16..19);
    uneven.insert(1, sample_text(19, 4 * length));
    vec![
        ("image.png", png(&texts(1..2))),
        ("animation.png", png(&texts(2..5))),
        ("members.gz", gzip(&texts(5..8))),
        ("archive.zip", zip(&texts(8..16))),
        ("uneven.zip", zip(&uneven)),
    ]
}

#[test]
fn default_output_does_not_depend_on_the_thread_limit() {
    for (name, input) in inputs(3_072) {
        assert_same_output_at_every_limit(name, &input, &[]);
    }
}

#[test]
#[ignore = "takes hours on a debug build; run with --release"]
fn max_output_does_not_depend_on_the_thread_limit_given_time_to_finish() {
    for (name, input) in inputs(1_024) {
        assert_same_output_at_every_limit(name, &input, &["--max", "--timeout", MAX_TIMEOUT]);
    }
}

/// Text of repeated words and numbers, so a parse finds matches at many
/// distances.
fn sample_text(seed: u32, length: usize) -> Vec<u8> {
    const WORDS: [&[u8]; 16] = [
        b"just ",
        b"one ",
        b"more ",
        b"thing ",
        b"the ",
        b"stream ",
        b"block ",
        b"tree ",
        b"code ",
        b"length ",
        b"match ",
        b"literal ",
        b"distance ",
        b"of ",
        b"and ",
        b"\n",
    ];
    let mut state = seed;
    let mut text = Vec::with_capacity(length + 16);
    while text.len() < length {
        state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        text.extend_from_slice(WORDS[(state >> 16) as usize % WORDS.len()]);
        if (state >> 8) % 16 == 0 {
            text.extend_from_slice(format!("{} ", state >> 22).as_bytes());
        }
    }
    text.truncate(length);
    text
}

enum Token {
    Literal(u8),
    Match { length: usize, distance: usize },
}

/// A greedy LZ77 parse with hash chains.
fn parse(data: &[u8]) -> Vec<Token> {
    let mut head = HashMap::<[u8; 3], usize>::new();
    let mut previous = vec![None; data.len()];
    let mut tokens = Vec::new();
    let mut position = 0;
    while position < data.len() {
        let (mut length, mut distance) = (0, 0);
        if let Some(key) = data.get(position..position + 3) {
            let mut candidate = head.get(key).copied();
            for _ in 0..32 {
                let Some(start) = candidate else { break };
                if position - start > 32_768 {
                    break;
                }
                let found = data[start..]
                    .iter()
                    .zip(&data[position..])
                    .take(258)
                    .take_while(|(a, b)| a == b)
                    .count();
                if found > length {
                    (length, distance) = (found, position - start);
                }
                candidate = previous[start];
            }
        }
        let advance = if length >= 3 {
            tokens.push(Token::Match { length, distance });
            length
        } else {
            tokens.push(Token::Literal(data[position]));
            1
        };
        let added = previous.iter_mut().enumerate().skip(position).take(advance);
        for (start, link) in added {
            if let Some(key) = data.get(start..start + 3) {
                *link = head.insert([key[0], key[1], key[2]], start);
            }
        }
        position += advance;
    }
    tokens
}

#[derive(Default)]
struct BitWriter {
    bytes: Vec<u8>,
    used: u32,
}

impl BitWriter {
    /// Write `count` bits of `value`, least significant first.
    fn bits(&mut self, value: usize, count: u32) {
        for bit in 0..count {
            if self.used == 0 {
                self.bytes.push(0);
            }
            *self.bytes.last_mut().unwrap() |= (((value >> bit) & 1) as u8) << self.used;
            self.used = (self.used + 1) % 8;
        }
    }

    /// Write a Huffman code, most significant bit first.
    fn code(&mut self, code: usize, length: u32) {
        for bit in (0..length).rev() {
            self.bits(code >> bit, 1);
        }
    }

    /// Write a literal/length symbol with the fixed codes.
    fn fixed_symbol(&mut self, symbol: usize) {
        match symbol {
            0..=143 => self.code(0x30 + symbol, 8),
            144..=255 => self.code(0x190 + symbol - 144, 9),
            256..=279 => self.code(symbol - 256, 7),
            _ => self.code(0xc0 + symbol - 280, 8),
        }
    }
}

/// Raw Deflate of fixed-code blocks, a new block every 1,000 tokens.
fn deflate(data: &[u8]) -> Vec<u8> {
    const LENGTH_BASE: [usize; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    const LENGTH_EXTRA: [u32; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    const DISTANCE_BASE: [usize; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    const DISTANCE_EXTRA: [u32; 30] = [
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
        13, 13,
    ];
    let tokens = parse(data);
    let mut writer = BitWriter::default();
    let blocks: Vec<_> = tokens.chunks(1_000).collect();
    for (index, block) in blocks.iter().enumerate() {
        writer.bits(usize::from(index + 1 == blocks.len()), 1);
        writer.bits(1, 2);
        for token in *block {
            match *token {
                Token::Literal(byte) => writer.fixed_symbol(usize::from(byte)),
                Token::Match { length, distance } => {
                    let code = LENGTH_BASE
                        .iter()
                        .rposition(|&base| base <= length)
                        .unwrap();
                    writer.fixed_symbol(257 + code);
                    writer.bits(length - LENGTH_BASE[code], LENGTH_EXTRA[code]);
                    let code = DISTANCE_BASE
                        .iter()
                        .rposition(|&base| base <= distance)
                        .unwrap();
                    writer.code(code, 5);
                    writer.bits(distance - DISTANCE_BASE[code], DISTANCE_EXTRA[code]);
                }
            }
        }
        writer.fixed_symbol(256);
    }
    writer.bytes
}

fn crc32(parts: &[&[u8]]) -> u32 {
    let mut crc = !0_u32;
    for &byte in parts.iter().flat_map(|part| part.iter()) {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg());
        }
    }
    !crc
}

fn zlib(data: &[u8]) -> Vec<u8> {
    let (mut a, mut b) = (1_u32, 0_u32);
    for &byte in data {
        a = (a + u32::from(byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    let mut stream = vec![0x78, 0x9c];
    stream.extend(deflate(data));
    stream.extend(((b << 16) | a).to_be_bytes());
    stream
}

/// The width of a test image; its height follows from its length.
const IMAGE_WIDTH: usize = 64;

/// An 8-bit grayscale PNG of the first image, animated through the rest.
fn png(images: &[Vec<u8>]) -> Vec<u8> {
    fn chunk(file: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        file.extend((data.len() as u32).to_be_bytes());
        file.extend(kind);
        file.extend(data);
        file.extend(crc32(&[&kind[..], data]).to_be_bytes());
    }
    let width = IMAGE_WIDTH as u32;
    let height = (images[0].len() / IMAGE_WIDTH) as u32;
    let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = [width.to_be_bytes(), height.to_be_bytes()].concat();
    header.extend([8, 0, 0, 0, 0]);
    chunk(&mut file, b"IHDR", &header);
    let animated = images.len() > 1;
    if animated {
        let control = [(images.len() as u32).to_be_bytes(), [0; 4]].concat();
        chunk(&mut file, b"acTL", &control);
    }
    let mut sequence = 0_u32;
    for (index, image) in images.iter().enumerate() {
        let rows: Vec<u8> = image
            .chunks(IMAGE_WIDTH)
            .flat_map(|row| std::iter::once(0).chain(row.iter().copied()))
            .collect();
        if animated {
            let mut control = [sequence, width, height, 0, 0]
                .iter()
                .flat_map(|field| field.to_be_bytes())
                .collect::<Vec<_>>();
            control.extend([0, 1, 0, 10, 0, 0]);
            chunk(&mut file, b"fcTL", &control);
            sequence += 1;
        }
        if index == 0 {
            chunk(&mut file, b"IDAT", &zlib(&rows));
        } else {
            let data = [sequence.to_be_bytes().to_vec(), zlib(&rows)].concat();
            chunk(&mut file, b"fdAT", &data);
            sequence += 1;
        }
    }
    chunk(&mut file, b"IEND", &[]);
    file
}

/// A GZIP file of one member per entry.
fn gzip(members: &[Vec<u8>]) -> Vec<u8> {
    let mut file = Vec::new();
    for member in members {
        file.extend([0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 0xff]);
        file.extend(deflate(member));
        file.extend(crc32(&[member.as_slice()]).to_le_bytes());
        file.extend((member.len() as u32).to_le_bytes());
    }
    file
}

/// A ZIP archive of Deflate members.
fn zip(members: &[Vec<u8>]) -> Vec<u8> {
    let mut file = Vec::new();
    let mut directory = Vec::new();
    for (index, member) in members.iter().enumerate() {
        let name = format!("member-{index}.txt");
        let compressed = deflate(member);
        // Version 2.0, no flags, Deflate, 1 January 1980, then the CRC and sizes.
        let mut fields = vec![20, 0, 0, 0, 8, 0, 0, 0, 0x21, 0];
        fields.extend(crc32(&[member.as_slice()]).to_le_bytes());
        fields.extend((compressed.len() as u32).to_le_bytes());
        fields.extend((member.len() as u32).to_le_bytes());
        fields.extend((name.len() as u16).to_le_bytes());
        fields.extend([0, 0]);
        directory.extend(0x0201_4b50_u32.to_le_bytes());
        directory.extend([20, 0]);
        directory.extend(&fields);
        // No comment, disk 0, no attributes, then the local record's offset.
        directory.extend([0; 10]);
        directory.extend((file.len() as u32).to_le_bytes());
        directory.extend(name.as_bytes());
        file.extend(0x0403_4b50_u32.to_le_bytes());
        file.extend(&fields);
        file.extend(name.as_bytes());
        file.extend(compressed);
    }
    let offset = file.len() as u32;
    file.extend(&directory);
    file.extend(0x0605_4b50_u32.to_le_bytes());
    file.extend([0; 4]);
    file.extend([(members.len() as u16).to_le_bytes(); 2].concat());
    file.extend((directory.len() as u32).to_le_bytes());
    file.extend(offset.to_le_bytes());
    file.extend([0, 0]);
    file
}
