//! Geometry and display metadata for resolved calendar occurrences.

use crate::error::RuleError;
use crate::schedule::alternation;
use crate::schedule::occurrence::{
    mark_conflicts, overlap, GridSlot, Occurrence, OccurrenceKind, SessionMark,
};
use crate::workspace::periods::TeachingPeriod;
use chrono::{NaiveTime, Timelike};
use std::cmp::Reverse;

pub(crate) fn finalize_agenda(
    mut blocks: Vec<Occurrence>,
    periods: &[TeachingPeriod],
) -> Result<Vec<Occurrence>, RuleError> {
    for block in &mut blocks {
        block.conflict = None;
        block.conflict_with = None;
    }
    alternation::pair_blocks(&mut blocks)?;
    mark_conflicts(&mut blocks)?;
    name_exam_clashes(&mut blocks);
    blocks.sort_by(|a, b| {
        a.start_time
            .cmp(&b.start_time)
            .then((a.kind == OccurrenceKind::Exam).cmp(&(b.kind == OccurrenceKind::Exam)))
            .then(a.key.cmp(&b.key))
    });
    place_on_grid(&mut blocks, periods);
    for block in &mut blocks {
        block.mark = session_mark(block);
        // A block for both 演習 and 実験 stands for two rooms.
        let alternation = block.alternation.as_ref();
        let both = alternation.is_some_and(|row| row.pair.is_some());
        block.room_editable = (block.mark == Some(SessionMark::Class) && !both).then_some(true);
    }
    Ok(blocks)
}

/// Names every other course's block an exam overlaps, on the exam.
fn name_exam_clashes(blocks: &mut [Occurrence]) {
    for i in 0..blocks.len() {
        // A cancelled exam collides with nothing, as `mark_conflicts` holds.
        if blocks[i].kind != OccurrenceKind::Exam || blocks[i].cancelled == Some(true) {
            continue;
        }
        let mut names = Vec::new();
        for j in 0..blocks.len() {
            let clashes = j != i
                && blocks[j].cancelled != Some(true)
                && blocks[j].course_id != blocks[i].course_id
                && overlap(&blocks[i], &blocks[j]).unwrap_or(false);
            if clashes {
                blocks[j].conflict = Some(true);
                names.push(blocks[j].title.clone());
            }
        }
        if !names.is_empty() {
            blocks[i].conflict = Some(true);
            blocks[i].conflict_with = Some(names)
        }
    }
}

fn session_mark(block: &Occurrence) -> Option<SessionMark> {
    let mark = match (block.kind, block.cancelled, block.quiz) {
        (OccurrenceKind::Event, ..) => return None,
        (_, Some(true), _) => SessionMark::Cancelled,
        (OccurrenceKind::Exam, _, Some(true)) => SessionMark::Quiz,
        (OccurrenceKind::Exam, ..) => SessionMark::Exam,
        (OccurrenceKind::Course, ..) => SessionMark::Class,
    };
    (block.planned != Some(true) || mark != SessionMark::Class).then_some(mark)
}

/// The grid a timetable draws: a class or exam whose times fall inside
/// teaching blocks fills the whole blocks it touches (an exam at 09:30–10:20
/// fills 1–2限), and blocks that then overlap sit side by side, the earlier
/// one on the left. `grid` stays empty for a block drawn at its own times
/// on its own.
pub(crate) fn place_on_grid(blocks: &mut [Occurrence], periods: &[TeachingPeriod]) {
    let teaching = periods.iter();
    let teaching: Vec<_> = teaching
        .filter_map(|period| Span::between(&period.start_time, &period.end_time))
        .collect();
    let spans = blocks.iter().map(|block| Span::on_grid(block, &teaching));
    let spans: Vec<Option<Span>> = spans.collect();
    let lanes = lanes(&spans);
    for ((block, span), lane) in blocks.iter_mut().zip(spans).zip(lanes) {
        block.grid = span.and_then(|span| {
            let moved = span.start_time != block.start_time || span.end_time != block.end_time;
            (lane.of > 1 || moved).then_some(GridSlot {
                start_time: span.start_time,
                end_time: span.end_time,
                lane: lane.index,
                lanes: lane.of,
            })
        });
    }
}

/// A time on the grid, as clocks and in minutes.
#[derive(Clone)]
struct Span {
    start_time: String,
    end_time: String,
    start: u32,
    end: u32,
}

impl Span {
    fn between(start_time: &str, end_time: &str) -> Option<Self> {
        let clock = |raw: &str| {
            let time = NaiveTime::parse_from_str(raw, "%H:%M").ok()?;
            Some(time.hour() * 60 + time.minute())
        };
        Some(Self {
            start: clock(start_time)?,
            end: clock(end_time)?,
            start_time: start_time.to_owned(),
            end_time: end_time.to_owned(),
        })
    }

    /// The time `block` fills: its own, on to the ends of the teaching blocks a
    /// class or an exam touches. None for one that has no place on the grid.
    fn on_grid(block: &Occurrence, teaching: &[Self]) -> Option<Self> {
        let own = Self::between(&block.start_time, &block.end_time)?;
        if own.end <= own.start || block.end_date.is_some() {
            return None;
        }
        if !matches!(block.kind, OccurrenceKind::Course | OccurrenceKind::Exam) {
            return Some(own);
        }
        let mut blocks = teaching.iter();
        let first = blocks.find(|period| (period.start..period.end).contains(&own.start));
        let mut blocks = teaching.iter();
        let last = blocks.find(|period| own.end > period.start && own.end <= period.end);
        let first = first.unwrap_or(&own).clone();
        let last = last.unwrap_or(&own).clone();
        Some(Self {
            start: first.start,
            start_time: first.start_time,
            end: last.end,
            end_time: last.end_time,
        })
    }
}

/// A block's column, and how many the blocks it overlaps share.
#[derive(Clone)]
struct Lane {
    index: u8,
    of: u8,
}

/// The lane of each span: the earlier ones, then the longer, take the first
/// free one on the left.
fn lanes(spans: &[Option<Span>]) -> Vec<Lane> {
    let placed = spans.iter().enumerate();
    let mut placed: Vec<_> = placed
        .filter_map(|(index, span)| Some((index, span.as_ref()?)))
        .collect();
    placed.sort_by_key(|(_, span)| (span.start, Reverse(span.end)));

    let mut lanes = vec![Lane { index: 0, of: 1 }; spans.len()];
    // The spans that overlap one another, directly or through others, and
    // where each of their lanes ends.
    let mut cluster: Vec<usize> = Vec::new();
    let mut lane_ends: Vec<u32> = Vec::new();
    for (index, span) in placed {
        if lane_ends.iter().all(|end| *end <= span.start) {
            share_width(&mut lanes, &cluster, lane_ends.len());
            cluster.clear();
            lane_ends.clear();
        }
        let lane = match lane_ends.iter().position(|end| *end <= span.start) {
            Some(free) => {
                lane_ends[free] = span.end;
                free
            }
            None => {
                lane_ends.push(span.end);
                lane_ends.len() - 1
            }
        };
        lanes[index].index = u8::try_from(lane).unwrap_or(u8::MAX);
        cluster.push(index);
    }
    share_width(&mut lanes, &cluster, lane_ends.len());
    lanes
}

fn share_width(lanes: &mut [Lane], cluster: &[usize], count: usize) {
    for &member in cluster {
        lanes[member].of = u8::try_from(count).unwrap_or(u8::MAX);
    }
}
