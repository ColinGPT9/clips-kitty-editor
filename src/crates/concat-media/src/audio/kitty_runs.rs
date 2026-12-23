// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors

//! Pieces of one sound at another speed or through a sound effect, treated
//! as one (Clips Kitty, PATCHES.md section 28).
//!
//! A clip played faster or slower with its pitch kept goes through the
//! stretcher. Cut in two, each piece had a stretcher of its own, which hears
//! silence before the piece and after it and starts its waves afresh: at the
//! cut the sound dipped by up to 4 dB and jumped, a click, though nothing
//! was taken out. Pieces that carry straight on from one another, on the
//! timeline and in the file, are stretched in one go here and parted again
//! in the graph, each then shaped and placed as before.
//!
//! A sound effect did the same: a reverb started from an empty room and a
//! noise reduction from silence at every cut. Pieces with the same effects
//! go through them once, ahead of the parting. The gain and the fades are
//! each piece's own and come after it.

use std::sync::Arc;

use super::{AudioClip, Heard, MIX_RATE};
use crate::samples::Stretching;

/// Pieces nearer than this many seconds, on the timeline and in the file,
/// carry on from one another: far less than a frame of the picture.
const TOUCH: f64 = 1e-4;

/// Pieces that carry on from one another, in order.
pub(super) struct Run {
    /// Which of the mix's clips.
    pub members: Vec<usize>,
    /// Where each starts in the run's sound, in samples of the mix, and
    /// where the last ends.
    marks: Vec<i64>,
    /// Seconds into the file where the run starts, and how many it takes.
    pub start: f64,
    pub span: f64,
    /// The whole run's stretch, for pieces that are stretched.
    pub stretching: Stretching,
    /// The effects every piece of it has, run once over them all; empty when
    /// they differ, and each piece keeps its own.
    pub chain: String,
}

/// One piece of a run's time map: from `out` seconds into the run, `clip`
/// from `from` seconds into its span, `source` seconds into the run's file.
struct Piece {
    out: f64,
    source: f64,
    from: f64,
    clip: AudioClip,
}

impl Piece {
    fn source_at(&self, at: f64) -> f64 {
        self.source + self.clip.source_at(self.from + at - self.out)
            - self.clip.source_at(self.from)
    }
}

/// The runs of two pieces or more among `clips`, each heard as `heard`
/// says, on a clock that starts at the timeline's `origin` second.
pub(super) fn runs(clips: &[AudioClip], heard: &[Heard], origin: f64) -> Vec<Run> {
    let begins = |index: usize| clips[index].start + heard[index].from;
    let ends = |index: usize| clips[index].start + heard[index].to;
    let source = |index: usize, at: f64| clips[index].source_start + clips[index].source_at(at);
    // As the file plays, through the same effects.
    let plain = |clip: &AudioClip| {
        clip.tempo.is_empty() && (clip.speed - 1.0).abs() < 1e-6 && !clip.filter_chain.is_empty()
    };
    let carries_on = |last: usize, next: usize| {
        let alike = match (clips[last].stretched(), clips[next].stretched()) {
            (true, true) => true,
            (false, false) => clips[last].filter_chain == clips[next].filter_chain,
            _ => false,
        };
        alike
            && clips[last].path == clips[next].path
            && clips[last].stream == clips[next].stream
            && (ends(last) - begins(next)).abs() < TOUCH
            && (source(last, heard[last].to) - source(next, heard[next].from)).abs() < TOUCH
    };
    let mut order: Vec<usize> = (0..clips.len())
        .filter(|&index| clips[index].stretched() || plain(&clips[index]))
        .collect();
    order.sort_by(|&one, &other| begins(one).total_cmp(&begins(other)));
    let mut found: Vec<Vec<usize>> = Vec::new();
    for index in order {
        let run = found
            .iter_mut()
            .find(|run| run.last().is_some_and(|&last| carries_on(last, index)));
        match run {
            Some(run) => run.push(index),
            None => found.push(vec![index]),
        }
    }
    found.retain(|members| members.len() > 1);

    let sample = |at: f64| ((at - origin) * f64::from(MIX_RATE)).round() as i64;
    found
        .into_iter()
        .map(|members| {
            let (first, last) = (members[0], members[members.len() - 1]);
            let marks: Vec<i64> = members
                .iter()
                .map(|&index| begins(index))
                .chain([ends(last)])
                .map(|at| sample(at) - sample(begins(first)))
                .collect();
            let start = source(first, heard[first].from);
            let chain = &clips[first].filter_chain;
            let shared = members
                .iter()
                .all(|&index| clips[index].filter_chain == *chain);
            let chain = if shared { chain.clone() } else { String::new() };
            let seconds = |mark: i64| mark as f64 / f64::from(MIX_RATE);
            let mut pieces: Vec<Piece> = Vec::with_capacity(members.len());
            for (&index, &mark) in members.iter().zip(&marks) {
                let out = seconds(mark);
                let reached = pieces.last().map_or(0.0, |piece| piece.source_at(out));
                pieces.push(Piece {
                    out,
                    // Never back: a rounding's worth is not heard twice.
                    source: (source(index, heard[index].from) - start).max(reached),
                    from: heard[index].from,
                    clip: clips[index].clone(),
                });
            }
            let length = seconds(marks[marks.len() - 1]);
            let map = move |at: f64| {
                let at = at.max(0.0);
                let next = pieces.partition_point(|piece| piece.out <= at);
                pieces[next.max(1) - 1].source_at(at)
            };
            Run {
                span: map(length),
                stretching: Stretching {
                    map: Arc::new(map),
                    length,
                },
                members,
                marks,
                start,
                chain,
            }
        })
        .collect()
}

impl Run {
    /// The samples of the whole run.
    pub fn samples(&self) -> i64 {
        self.marks[self.marks.len() - 1]
    }

    /// The graph's way from the run's one input, `label`, to its pieces,
    /// each under the name its clip's own input would have. The input starts
    /// `lead` seconds ahead of the run (see [`Heard::lead`]).
    pub fn parted(&self, label: &str, lead: f64) -> String {
        let count = self.members.len();
        let names: String = self
            .members
            .iter()
            .map(|index| format!("[{label}p{index}]"))
            .collect();
        let mut spec = if lead > 0.0 {
            format!("[{label}]atrim=start={lead:.6},asetpts=PTS-STARTPTS,")
        } else if lead < -0.0005 {
            format!("[{label}]adelay=delays={:.3}:all=1,", -lead * 1000.0)
        } else {
            format!("[{label}]")
        };
        if !self.chain.is_empty() {
            spec.push_str(&self.chain);
            spec.push(',');
        }
        spec.push_str(&format!(
            "aresample={MIX_RATE},asetpts=N/SR/TB,asplit={count}{names};"
        ));
        for (at, (index, mark)) in self.members.iter().zip(self.marks.windows(2)).enumerate() {
            // What an effect rings on with past the last piece is heard, as
            // it is past any clip.
            let end = if at + 1 < count {
                format!(":end_sample={}", mark[1])
            } else {
                String::new()
            };
            spec.push_str(&format!(
                "[{label}p{index}]atrim=start_sample={}{end},asetpts=PTS-STARTPTS[{index}:a];",
                mark[0]
            ));
        }
        spec
    }
}
