// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

//! Structural Deflate optimization, from validated input to emitted candidates.
//!
//! `parse` and `model` retain the source spelling and decoded bytes; `huffman`,
//! `header` and `block` price and emit block representations; `search` and
//! `stream` change token spelling and block boundaries; `optimize` schedules
//! the routes and validates the result. `docs/architecture.md` lists every
//! module.

mod bitstream;
mod block;
mod budget;
mod chained;
mod concat;
mod distance_band;
mod header;
mod huffman;
mod joint;
mod minima;
mod model;
mod optimize;
mod parse;
mod plan_store;
mod restore;
mod search;
mod settled;
mod slide;
pub(crate) mod source_recode;
mod stop;
pub(crate) mod stream;
mod symbol_set;
pub(crate) mod workers;

pub(crate) use block::release_thread_block_plans;
pub(crate) use concat::{JoinPart, StreamJoiner};
pub(crate) use header::release_thread_header_plans;
#[cfg(test)]
pub(crate) use optimize::DefaultEndpoint;
pub(crate) use optimize::{
    inspect_early_max_lineage, inspect_raw_prefix, optimize_raw,
    optimize_raw_prefix_with_floor_and_grace, DefaultFloor, RawInfo, RawOptimization,
    SplitRefinementKeys, TerminalSearchMemo,
};
pub(crate) use parse::{
    decoded_bytes_for_comparison, decoded_bytes_for_storage, parse_stream_reaching,
    raw_stream_decodes_to,
};
pub(crate) use settled::{
    current_settled_streams, default_fixed_point_runs_beside, with_default_fixed_point_beside,
    with_settled_streams, SettledStreams,
};
pub(crate) use stop::timeout_grace;

#[cfg(test)]
pub(crate) mod test_support;
