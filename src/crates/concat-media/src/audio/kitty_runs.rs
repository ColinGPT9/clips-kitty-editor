// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors

//! Pieces of one sound at another speed, stretched as one (Clips Kitty,
//! PATCHES.md section 28).
//!
//! A clip played faster or slower with its pitch kept goes through the
//! stretcher. Cut in two, each piece had a stretcher of its own, which hears
//! silence before the piece and after it and starts its waves afresh: at the
//! cut the sound dipped by up to 4 dB and jumped, a click, though nothing
//! was taken out. Pieces that carry straight on from one another, on the
//! timeline and in the file, are stretched in one go here and parted again
//! in the graph, each then shaped and placed as before.

use std::sync::Arc;

use super::{AudioClip, Heard, MIX_RATE};
use crate::samples::Stretching;

/// Pieces nearer than this many seconds, on the timeline and in the file,
/// carry on from one another: far less than a frame of the picture.
const TOUCH: f64 = 1e-4;

/// Stretched pieces that carry on from one another, in order.
pub(super) struct Run {
    /// Which of the mix's clips.
    pub members: Vec<usize>,
    /// Where each starts in the run's sound, in samples of the mix, and
    /// where the last ends.
    marks: Vec<i64>,
    /// Seconds into the file where the run starts, and how many it takes.
    pub start: f64,
    pub span: f64,
    /// The whole run's stretch.
    pub stretching: Stretching,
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
    let carries_on = |last: usize, next: usize| {
        clips[last].path == clips[next].path
            && clips[last].stream == clips[next].stream
            && (ends(last) - begins(next)).abs() < TOUCH
            && (source(last, heard[last].to) - source(next, heard[next].from)).abs() < TOUCH
    };
    let mut order: Vec<usize> = (0..clips.len())
        .filter(|&index| clips[index].stretched())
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
    /// each under the name its clip's own input would have.
    pub fn parted(&self, label: &str) -> String {
        let count = self.members.len();
        let names: String = self
            .members
            .iter()
            .map(|index| format!("[{label}p{index}]"))
            .collect();
        let mut spec = format!("[{label}]asplit={count}{names};");
        for (index, mark) in self.members.iter().zip(self.marks.windows(2)) {
            spec.push_str(&format!(
                "[{label}p{index}]atrim=start_sample={}:end_sample={},asetpts=PTS-STARTPTS[{index}:a];",
                mark[0], mark[1]
            ));
        }
        spec
    }
}
