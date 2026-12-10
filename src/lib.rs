// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

//! Deflate optimization with container-aware, compatibility-safe rewriting.
//!
//! Columbo is a structural optimizer, not a recompressor: it never searches
//! for new LZ77 matches and never calls Zopfli, libdeflate, or a similar
//! compressor. It re-encodes the input's existing tokens, choosing block
//! boundaries and Huffman codes, and may spell an existing match as its
//! decoded literals or as shorter matches at the same distance when that is
//! cheaper.
//!
//! The input [`Format`] is passed separately from [`Options`]. Callers can name
//! it for deterministic handling, or pass [`Format::Auto`] to detect it as the
//! CLI does.

#![forbid(unsafe_code)]

mod checksum;
mod cli;
mod deflate;
mod error;
mod format;
mod options;
mod progress;
mod sort;
mod terminal;

use std::fmt;
use std::ops::ControlFlow;

pub use error::{Error, ErrorKind, Result};
pub use options::{
    Format, Options, DEFAULT_TIMEOUT, MAX_DECODED_BYTES, MAX_EXPANSION_RATIO, MAX_INPUT_BYTES,
    MAX_TIMEOUT, MIN_EXPANSION_LIMIT_BYTES, MIN_TIMEOUT,
};

/// Metadata that a rewrite would invalidate, so Columbo returns the file
/// unchanged unless [`Options::strip_metadata`] removes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum BlockingMetadata {
    /// A PNG chunk of this type: a signature, such as `caBX` or `dSIG`, or an
    /// unknown ancillary chunk marked unsafe to copy.
    PngChunk([u8; 4]),
    /// A GZIP extra field holding a BGZF block size, which readers and the
    /// file's indexes use to find each member.
    Bgzf,
    /// A GZIP extra field holding a dictzip or idzip table of chunk sizes for
    /// random access.
    Dictzip,
    /// An APK signing block before a ZIP central directory, which signs the
    /// archive's bytes (APK Signature Scheme v2 and later).
    ApkSigningBlock,
    /// A `Cr24` header before a ZIP archive, which holds a Chrome extension's
    /// signatures over the archive's bytes.
    CrxHeader,
    /// An Authenticode signature on a Windows executable before a ZIP archive,
    /// a self-extractor, which also signs the archive's bytes.
    AuthenticodeSignature,
}

impl fmt::Display for BlockingMetadata {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The PNG parser accepts only letters in chunk types.
        let (name, kind) = match self {
            Self::PngChunk(chunk) => (std::str::from_utf8(chunk).unwrap_or("PNG"), " chunk"),
            Self::Bgzf => ("BGZF", " extra field"),
            Self::Dictzip => ("dictzip", " extra field"),
            Self::ApkSigningBlock => ("APK", " signing block"),
            Self::CrxHeader => ("CRX", " header"),
            Self::AuthenticodeSignature => ("Authenticode", " signature"),
        };
        formatter.write_str(name)?;
        formatter.write_str(kind)
    }
}

/// The result of one optimization run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Optimization {
    /// The selected file or stream bytes.
    pub data: Vec<u8>,
    /// Bits saved by the selected output, counting bytes first, then meaningful bits.
    ///
    /// A shorter file saves eight bits per removed byte. When the byte length
    /// is unchanged, this is the total reduction in meaningful payload bits
    /// across all optimized streams: Deflate bits excluding final-byte padding,
    /// with a ZIP member converted to Store counted as its decoded size in
    /// bits. Call [`Optimization::should_replace`] to also account for a
    /// mandatory, equal-sized wrapper normalization.
    pub bits_saved: u64,
    /// Whether search reached its deadline.
    pub timed_out: bool,
    /// Extraneous payload bytes removed by [`Options::strip_metadata`]
    /// (`--strip`), excluding metadata and compression savings. Zeroed Deflate
    /// padding bits are not counted.
    pub removed_data_bytes: u64,
    /// Meaningful Deflate bits of the selected output, which orders two
    /// results of the same input that have the same length.
    output_deflate_bits: u64,
    rewrite_required: bool,
    blocking_metadata: Option<BlockingMetadata>,
}

impl Optimization {
    pub(crate) fn from_metrics(
        source_bytes: usize,
        data: Vec<u8>,
        source_deflate_bits: u64,
        output_deflate_bits: u64,
        timed_out: bool,
    ) -> Self {
        let bits_saved = match source_bytes.cmp(&data.len()) {
            std::cmp::Ordering::Greater => u64::try_from(source_bytes - data.len())
                .map_or(u64::MAX, |bytes| bytes.saturating_mul(8)),
            std::cmp::Ordering::Equal => source_deflate_bits.saturating_sub(output_deflate_bits),
            std::cmp::Ordering::Less => 0,
        };
        Self {
            data,
            bits_saved,
            timed_out,
            removed_data_bytes: 0,
            output_deflate_bits,
            rewrite_required: false,
            blocking_metadata: None,
        }
    }

    /// Whether the selected bytes should replace the source representation.
    ///
    /// Usually equivalent to `bits_saved != 0`, with [`Options::strip_metadata`]
    /// too: what it removes counts as saved bytes, and zeroed padding alone
    /// saves nothing. Also true for a mandatory equal-sized wrapper
    /// normalization (a ZIP member of at most four decoded bytes changed from
    /// Deflate to Store).
    pub fn should_replace(&self) -> bool {
        self.bits_saved != 0 || self.rewrite_required
    }

    /// The metadata that made Columbo return the source unchanged, because a
    /// rewrite would invalidate it. Setting [`Options::strip_metadata`] removes
    /// it and allows optimization.
    pub fn blocking_metadata(&self) -> Option<BlockingMetadata> {
        self.blocking_metadata
    }

    /// The source unchanged, with zero bit metrics, because a rewrite would
    /// invalidate `metadata`. Kept out of line, off the optimization path.
    #[cold]
    #[inline(never)]
    pub(crate) fn blocked(source: &[u8], metadata: BlockingMetadata) -> Result<Self> {
        Ok(Self {
            data: format::try_copy_bytes(source, "unchanged output")?,
            bits_saved: 0,
            timed_out: false,
            removed_data_bytes: 0,
            output_deflate_bits: 0,
            rewrite_required: false,
            blocking_metadata: Some(metadata),
        })
    }

    pub(crate) fn require_rewrite(&mut self) {
        self.rewrite_required = true;
    }

    /// Take the result of a later pass over this result's data when it is
    /// strictly smaller, in bytes and then in meaningful bits, and return
    /// whether it was. `source_bytes` is the length of the input this result
    /// was made from; the later pass's own savings are against this result.
    pub(crate) fn replace_with_later_pass(&mut self, source_bytes: usize, later: Self) -> bool {
        self.timed_out |= later.timed_out;
        let bytes = self.data.len();
        let smaller =
            later.data.len() < bytes || (later.data.len() == bytes && later.bits_saved != 0);
        if !smaller {
            return false;
        }
        self.bits_saved = match source_bytes.cmp(&later.data.len()) {
            std::cmp::Ordering::Greater => u64::try_from(source_bytes - later.data.len())
                .map_or(u64::MAX, |bytes| bytes.saturating_mul(8)),
            // Both passes kept the source's length, so their bits add up.
            std::cmp::Ordering::Equal if bytes == source_bytes => {
                self.bits_saved.saturating_add(later.bits_saved)
            }
            _ => 0,
        };
        self.removed_data_bytes = self
            .removed_data_bytes
            .saturating_add(later.removed_data_bytes);
        self.output_deflate_bits = later.output_deflate_bits;
        self.rewrite_required |= later.rewrite_required;
        self.data = later.data;
        true
    }

    /// This result's size, in bytes and then meaningful bits, which orders the
    /// results of one input.
    pub(crate) fn size(&self) -> (usize, u64) {
        (self.data.len(), self.output_deflate_bits)
    }

    pub(crate) fn with_removed_data(mut self, bytes: usize) -> Self {
        self.removed_data_bytes = bytes as u64;
        self
    }
}

/// Optimize one raw Deflate stream or supported container.
///
/// The output is never larger than the input, except in strict mode when it
/// must complete an incomplete dynamic Huffman code or rewrite the
/// non-standard symbol-284 spelling of length 258. Highly fragmented streams,
/// and very large streams of short tokens, can exceed an internal memory
/// budget for the parsed model before reaching the configurable byte limits.
pub fn optimize(input: &[u8], format: Format, options: &Options) -> Result<Optimization> {
    let result = format::optimize(input, format, options);
    deflate::release_thread_header_plans();
    deflate::release_thread_block_plans();
    result
}

/// [`optimize`], handing the result so far to `on_run` as `--repeat` runs, so
/// a caller can keep it before the next run starts.
///
/// With [`Options::repeat`], `on_run` receives the result after the first run
/// when that run changed the input, then after each later run that made it
/// strictly smaller; [`ControlFlow::Break`] stops the runs and returns the
/// result so far. The final result is the last one `on_run` received, unless
/// it received none. Without `repeat`, `on_run` is never called.
pub fn optimize_with_runs(
    input: &[u8],
    format: Format,
    options: &Options,
    on_run: &mut dyn FnMut(&Optimization) -> ControlFlow<()>,
) -> Result<Optimization> {
    let result = format::optimize_with_runs(input, format, options, on_run);
    deflate::release_thread_header_plans();
    deflate::release_thread_block_plans();
    result
}

/// Count the independent Deflate streams Columbo can inspect in one input.
///
/// Container declarations alone are not trusted: PNG/APNG and GZIP inputs are
/// parsed far enough to distinguish physical streams, and only unencrypted,
/// non-empty Deflate ZIP members are counted. PNG counts include fdAT frames
/// and zlib-compressed metadata chunks. Chunks and ZIP entries that
/// [`Options::strip_metadata`] removes are not counted.
pub fn deflate_stream_count(input: &[u8], format: Format, options: &Options) -> Result<usize> {
    format::deflate_stream_count(input, format, options)
}

/// The command-line program's entry point, kept in the library so the program
/// shares one copy of the code both use. Not part of the library API.
#[doc(hidden)]
pub fn run_cli() -> std::result::Result<(), u8> {
    cli::run()
}

#[cfg(test)]
mod tests;
