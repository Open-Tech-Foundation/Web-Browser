//! How large the tracks of a grid are: CSS Grid Layout 2 §12.
//!
//! This is the same for columns and rows. What the items need is worked out before, so that
//! nothing in here asks for a layout.

use std::ops::Range;

use otf_browser_style::values::{Breadth, LengthPercentage, TrackSize};

use crate::Length;

/// What the least size of a track comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Least {
    Fixed,
    MinContent,
    MaxContent,
    Auto,
}

/// What its greatest size comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Most {
    Fixed,
    MinContent,
    MaxContent,
    Auto,
    /// `fit-content()`.
    Fit(Length),
    /// `fr`.
    Flex(f64),
}

/// A row or a column.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Track {
    least: Least,
    most: Most,
    pub size: Length,
    /// How large it can get. There is none if that is not known yet.
    limit: Option<Length>,
    /// Whether its limit was just found, so that it can still be raised.
    grows: bool,
    /// Whether it is one of `auto-fit` that has no items. Then it takes no gap either.
    is_gone: bool,
    /// Where it begins.
    pub start: Length,
}

impl Track {
    /// Percentages are of `all`. If that is not known they count as `auto`.
    pub fn new(size: &TrackSize, all: Option<Length>) -> Self {
        let read = |length: &LengthPercentage| {
            if all.is_none() && length.has_percent() {
                return None;
            }
            Some(Length::of(length, all.unwrap_or_default()).or_zero())
        };
        let least = |breadth: &Breadth| match breadth {
            Breadth::Length(length) => {
                read(length).map_or((Least::Auto, Length::ZERO), |length| (Least::Fixed, length))
            }
            Breadth::MinContent => (Least::MinContent, Length::ZERO),
            Breadth::MaxContent => (Least::MaxContent, Length::ZERO),
            Breadth::Auto | Breadth::Flex(_) => (Least::Auto, Length::ZERO),
        };
        let most = |breadth: &Breadth| match breadth {
            Breadth::Length(length) => match read(length) {
                Some(length) => (Most::Fixed, Some(length)),
                None => (Most::Auto, None),
            },
            Breadth::MinContent => (Most::MinContent, None),
            Breadth::MaxContent => (Most::MaxContent, None),
            Breadth::Auto => (Most::Auto, None),
            Breadth::Flex(factor) => (Most::Flex(*factor), None),
        };
        let ((least, size), (most, limit)) = match size {
            TrackSize::Breadth(both) => (least(both), most(both)),
            TrackSize::MinMax(from, to) => (least(from), most(to)),
            TrackSize::FitContent(length) => (
                (Least::Auto, Length::ZERO),
                (read(length).map_or(Most::MaxContent, Most::Fit), None),
            ),
        };
        Self {
            least,
            most,
            size,
            limit: limit.map(|limit| limit.max(size)),
            grows: false,
            is_gone: false,
            start: Length::ZERO,
        }
    }

    /// One of `auto-fit` without items.
    pub fn gone() -> Self {
        Self {
            least: Least::Fixed,
            most: Most::Fixed,
            size: Length::ZERO,
            limit: Some(Length::ZERO),
            grows: false,
            is_gone: true,
            start: Length::ZERO,
        }
    }

    /// §7.2.3.2: the size that counts when `auto-fill` looks how many fit.
    pub fn definite(&self) -> Length {
        self.limit.unwrap_or(self.size)
    }

    /// Its size, if nothing can change that.
    fn fixed(&self) -> Option<Length> {
        (self.least == Least::Fixed && self.limit == Some(self.size)).then_some(self.size)
    }

    fn flex(&self) -> Option<f64> {
        match self.most {
            Most::Flex(factor) => Some(factor),
            _ => None,
        }
    }

    pub fn has_auto_least(&self) -> bool {
        self.least == Least::Auto
    }

    pub fn is_flexible(&self) -> bool {
        self.flex().is_some()
    }
}

/// How often a gap comes between some tracks, and what that takes.
fn gaps(tracks: &[Track], gap: Length) -> Length {
    let count = tracks.iter().filter(|track| !track.is_gone).count();
    times(gap, count.saturating_sub(1))
}

fn times(length: Length, count: usize) -> Length {
    let count = u32::try_from(count).unwrap_or(u32::MAX);
    Length::from_px(length.to_px() * f64::from(count))
}

/// What tracks take together, with the gaps between them.
pub(crate) fn total(tracks: &[Track], gap: Length) -> Length {
    (tracks.iter()).fold(gaps(tracks, gap), |all, track| all + track.size)
}

/// The same, if it is already known because all are fixed.
pub(crate) fn fixed_total(tracks: &[Track], gap: Length) -> Option<Length> {
    let mut all = gaps(tracks, gap);
    for track in tracks {
        all += track.fixed()?;
    }
    Some(all)
}

/// The most that they can take together, if they all have a fixed limit.
pub(crate) fn most_total(tracks: &[Track], gap: Length) -> Option<Length> {
    let mut all = gaps(tracks, gap);
    for track in tracks {
        all += track.limit.filter(|_| track.most == Most::Fixed)?;
    }
    Some(all)
}

/// Puts them after each other from `at` on, with `between` added to each gap.
pub(crate) fn line_up(tracks: &mut [Track], gap: Length, (at, between): (Length, Length)) {
    let mut end = at;
    let mut is_first = true;
    for track in tracks {
        if !track.is_gone {
            if !is_first {
                end += gap + between;
            }
            is_first = false;
        }
        track.start = end;
        end += track.size;
    }
}

/// How many of them count when they are aligned.
pub(crate) fn count(tracks: &[Track]) -> usize {
    tracks.iter().filter(|track| !track.is_gone).count()
}

/// From where to where some tracks go.
pub(crate) fn area(tracks: &[Track], range: &Range<usize>) -> (Length, Length) {
    let tracks = tracks.get(range.clone()).unwrap_or_default();
    match (tracks.first(), tracks.last()) {
        (Some(first), Some(last)) => (first.start, last.start + last.size),
        _ => (Length::ZERO, Length::ZERO),
    }
}

/// The room that there is for all tracks.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Space {
    Known(Length),
    /// As small as what is in them allows.
    Least,
    /// As large as what is in them needs.
    Most,
    /// The same, but the box around them has limits.
    Open {
        least: Length,
        most: Length,
    },
}

/// What an item needs of its tracks, margins included.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Need {
    pub tracks: Range<usize>,
    /// What it cannot do without.
    pub least: Length,
    pub min_content: Length,
    pub max_content: Length,
}

/// Whether it matters what an item in these tracks needs.
pub(crate) fn asks(tracks: &[Track], space: Space) -> bool {
    tracks.iter().any(|track| {
        track.least != Least::Fixed
            || match track.most {
                Most::Fixed => false,
                Most::Flex(_) => matches!(space, Space::Most | Space::Open { .. }),
                _ => true,
            }
    })
}

/// Which size of the tracks is raised.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Raise {
    Size,
    Limit,
}

/// Something that takes a part of what is shared out.
struct Taker {
    at: usize,
    /// How much it can take. There is none if there is no end to that.
    room: Option<Length>,
    taken: Length,
}

/// Shares `rest` out in equal parts, as far as there is room, and gives what is left.
fn share(takers: &mut [Taker], mut rest: Length) -> Length {
    takers.sort_by_key(|taker| taker.room.unwrap_or(Length::MAX));
    let mut left = takers.len();
    for taker in takers {
        let part = part_of(rest, left);
        let part = taker.room.map_or(part, |room| part.min(room.or_zero()));
        taker.taken += part;
        rest -= part;
        left = left.saturating_sub(1);
    }
    rest
}

/// One of `count` equal parts. If the others are taken after it, they add up.
fn part_of(all: Length, count: usize) -> Length {
    let count = u32::try_from(count).unwrap_or(u32::MAX).max(1);
    Length::from_px(all.to_px() / f64::from(count))
}

/// Shares `rest` out in parts that are as large as the weights say.
fn share_by_weight(parts: &mut [(f64, &mut Length)], rest: Length) {
    let all: f64 = parts.iter().map(|(weight, _)| weight).sum();
    let (mut before, mut given) = (0.0, Length::ZERO);
    for (weight, size) in parts {
        // The sum is rounded, not each part, so that it adds up.
        before += *weight;
        let now = Length::from_px(rest.to_px() * (before / all));
        **size += now - given;
        given = now;
    }
}

/// The tracks of one direction while they are sized.
struct Sizing<'t> {
    tracks: &'t mut [Track],
    gap: Length,
    /// How much each gets in one step: §12.5.1. All zero between two steps.
    planned: Vec<Length>,
}

/// Sizes the tracks. `stretches` is whether `auto` ones take what is left.
pub(crate) fn size(
    tracks: &mut [Track],
    needs: &[Need],
    gap: Length,
    space: Space,
    stretches: bool,
) {
    let mut sizing = Sizing {
        planned: vec![Length::ZERO; tracks.len()],
        tracks,
        gap,
    };
    sizing.fit_content(needs, space);
    sizing.maximize(space);
    sizing.expand(needs, space);
    if stretches {
        sizing.stretch(space);
    }
}

impl Sizing<'_> {
    fn of(&self, need: &Need) -> &[Track] {
        self.tracks.get(need.tracks.clone()).unwrap_or_default()
    }

    fn total(&self) -> Length {
        total(self.tracks, self.gap)
    }

    /// §12.5: makes them as large as what is in them.
    fn fit_content(&mut self, needs: &[Need], space: Space) {
        let is_flexible = |need: &&Need| self.of(need).iter().any(Track::is_flexible);
        let (over_flexible, mut others): (Vec<&Need>, Vec<&Need>) =
            needs.iter().partition(is_flexible);
        others.sort_by_key(|need| need.tracks.len());
        for group in others.chunk_by(|one, other| one.tracks.len() == other.tracks.len()) {
            self.fit_group(group, space, false);
        }
        self.fit_group(&over_flexible, space, true);
        for track in &mut *self.tracks {
            track.limit = track.limit.or(Some(track.size));
        }
    }

    fn fit_group(&mut self, group: &[&Need], space: Space, is_flex: bool) {
        if group.is_empty() {
            return;
        }
        // What an item needs, but no more than its tracks can have.
        let limited = |sizing: &Self, need: &Need, wanted: Length| {
            let tracks = sizing.of(need);
            let mut most = gaps(tracks, sizing.gap);
            for track in tracks {
                most += match track.most {
                    Most::Fixed => track.limit.unwrap_or(Length::MAX),
                    Most::Fit(limit) => limit,
                    _ => Length::MAX,
                };
            }
            wanted.min(most).max(need.least)
        };
        let is_open = |track: &Track| track.most != Most::Fixed;
        let holds_all = |track: &Track| match track.most {
            Most::MaxContent | Most::Auto | Most::Flex(_) => true,
            Most::Fit(limit) => track.size < limit,
            Most::Fixed | Most::MinContent => false,
        };
        let is_narrow = matches!(space, Space::Least | Space::Most);
        self.raise(
            group,
            (Raise::Size, is_flex),
            |sizing, need| {
                if is_narrow {
                    limited(sizing, need, need.min_content)
                } else {
                    need.least
                }
            },
            |track| track.least != Least::Fixed,
            is_open,
        );
        self.raise(
            group,
            (Raise::Size, is_flex),
            |_, need| need.min_content,
            |track| matches!(track.least, Least::MinContent | Least::MaxContent),
            is_open,
        );
        // Items in one track only do this if that asks for `max-content`.
        let is_spanning = is_flex || group.iter().any(|need| need.tracks.len() > 1);
        if matches!(space, Space::Most) && is_spanning {
            self.raise(
                group,
                (Raise::Size, is_flex),
                |sizing, need| limited(sizing, need, need.max_content),
                |track| matches!(track.least, Least::Auto | Least::MaxContent),
                holds_all,
            );
        }
        self.raise(
            group,
            (Raise::Size, is_flex),
            |_, need| need.max_content,
            |track| track.least == Least::MaxContent,
            holds_all,
        );
        if is_flex {
            return;
        }
        self.raise(
            group,
            (Raise::Limit, false),
            |_, need| need.min_content,
            is_open,
            |_| true,
        );
        self.raise(
            group,
            (Raise::Limit, false),
            |_, need| need.max_content,
            |track| matches!(track.most, Most::MaxContent | Most::Auto | Most::Fit(_)),
            |_| true,
        );
        for need in group {
            for track in self.tracks.get_mut(need.tracks.clone()).unwrap_or_default() {
                track.grows = false;
                if let Most::Fit(limit) = track.most {
                    track.limit = track.limit.map(|own| own.min(limit.max(track.size)));
                }
            }
        }
    }

    /// §12.5.1: raises one size of the tracks that are `affected` until all items of a
    /// group have what they need. `beyond` are those that go on when all are at their limit.
    fn raise(
        &mut self,
        group: &[&Need],
        (raise, is_flex): (Raise, bool),
        amount: impl Fn(&Self, &Need) -> Length,
        affected: impl Fn(&Track) -> bool,
        beyond: impl Fn(&Track) -> bool,
    ) {
        let affected = |track: &Track| affected(track) && (!is_flex || track.is_flexible());
        let size_of = |track: &Track| match raise {
            Raise::Size => track.size,
            Raise::Limit => track.limit.unwrap_or(track.size),
        };
        for need in group {
            let tracks = self.of(need);
            let mut takers: Vec<Taker> = Vec::new();
            // The others take what the first ones have no room for.
            let mut others: Vec<Taker> = Vec::new();
            let mut taken = gaps(tracks, self.gap);
            for (at, track) in need.tracks.clone().zip(tracks) {
                taken += size_of(track);
                let is_affected = affected(track);
                if !is_affected && (is_flex || raise == Raise::Limit) {
                    continue;
                }
                let limit = match (raise, track.limit) {
                    (Raise::Limit, Some(_)) if track.grows => None,
                    (_, limit) => limit,
                };
                let limit = match track.most {
                    Most::Fit(most) => Some(limit.unwrap_or(most).min(most)),
                    _ => limit,
                };
                let list = if is_affected {
                    &mut takers
                } else {
                    &mut others
                };
                list.push(Taker {
                    at,
                    room: limit.map(|limit| (limit - size_of(track)).or_zero()),
                    taken: Length::ZERO,
                });
            }
            let mut rest = amount(self, need) - taken;
            if rest <= Length::ZERO || takers.is_empty() {
                continue;
            }
            let factor = |at: usize| self.tracks.get(at).and_then(Track::flex).unwrap_or(0.0);
            let factors: f64 = takers.iter().map(|taker| factor(taker.at)).sum();
            if is_flex && factors > 0.0 {
                let parts = takers.iter_mut();
                let mut parts: Vec<_> = parts
                    .map(|taker| (factor(taker.at), &mut taker.taken))
                    .collect();
                // Less than 1fr together only counts for that part of it.
                let by_weight = Length::from_px(rest.to_px() * factors.min(1.0));
                share_by_weight(&mut parts, by_weight);
                rest -= by_weight;
                let mut left = takers.len();
                for taker in &mut takers {
                    let part = part_of(rest, left);
                    taker.taken += part;
                    rest -= part;
                    left = left.saturating_sub(1);
                }
            } else {
                rest = share(&mut takers, rest);
                rest = share(&mut others, rest);
                if rest > Length::ZERO {
                    let goes_on = |taker: &Taker| self.tracks.get(taker.at).is_some_and(&beyond);
                    let is_any = !takers.iter().any(goes_on);
                    let mut left = takers.iter().filter(|t| is_any || goes_on(t)).count();
                    for taker in &mut takers {
                        if is_any || goes_on(taker) {
                            let part = part_of(rest, left);
                            taker.taken += part;
                            rest -= part;
                            left = left.saturating_sub(1);
                        }
                    }
                }
            }
            for taker in takers.into_iter().chain(others) {
                if let Some(planned) = self.planned.get_mut(taker.at) {
                    *planned = (*planned).max(taker.taken);
                }
            }
        }
        for need in group {
            let range = need.tracks.clone();
            let tracks = self.tracks.get_mut(range.clone()).unwrap_or_default();
            let planned = self.planned.get_mut(range).unwrap_or_default();
            for (track, planned) in tracks.iter_mut().zip(planned) {
                let more = std::mem::take(planned);
                if !affected(track) && more == Length::ZERO {
                    continue;
                }
                match raise {
                    Raise::Size => {
                        track.size += more;
                        track.limit = track.limit.map(|limit| limit.max(track.size));
                    }
                    Raise::Limit => {
                        track.grows |= track.limit.is_none();
                        track.limit = Some(track.limit.unwrap_or(track.size) + more);
                    }
                }
            }
        }
    }

    /// §12.6: lets them grow up to their limits.
    fn maximize(&mut self, space: Space) {
        let limit = |track: &Track| track.limit.unwrap_or(track.size);
        let all =
            (self.tracks.iter()).fold(gaps(self.tracks, self.gap), |all, track| all + limit(track));
        let room = match space {
            Space::Known(room) => room,
            Space::Least => return,
            Space::Most => Length::MAX,
            Space::Open { most, .. } => most,
        };
        if all <= room {
            for track in &mut *self.tracks {
                track.size = limit(track);
            }
            return;
        }
        let rest = room - self.total();
        if rest <= Length::ZERO {
            return;
        }
        let mut takers: Vec<Taker> = (self.tracks.iter().enumerate())
            .map(|(at, track)| Taker {
                at,
                room: Some(limit(track) - track.size),
                taken: Length::ZERO,
            })
            .collect();
        share(&mut takers, rest);
        for taker in takers {
            if let Some(track) = self.tracks.get_mut(taker.at) {
                track.size += taker.taken;
            }
        }
    }

    /// §12.7: gives `fr` tracks their share.
    fn expand(&mut self, needs: &[Need], space: Space) {
        if !self.tracks.iter().any(Track::is_flexible) {
            return;
        }
        let all = |sizing: &Self, room: Length| one_fr(sizing.tracks, sizing.gap, room);
        let fr = match space {
            Space::Known(room) => all(self, room),
            Space::Least => 0.0,
            Space::Most | Space::Open { .. } => {
                let of_track = |track: &Track| Some(track.size.to_px() / track.flex()?.max(1.0));
                let mut fr = (self.tracks.iter().filter_map(of_track)).fold(0.0, f64::max);
                for need in needs {
                    let tracks = self.of(need);
                    if tracks.iter().any(Track::is_flexible) {
                        fr = fr.max(one_fr(tracks, self.gap, need.max_content));
                    }
                }
                if let Space::Open { least, most } = space {
                    let size = |track: &Track| match track.flex() {
                        Some(factor) => track.size.max(Length::from_px(factor * fr)),
                        None => track.size,
                    };
                    let taken = (self.tracks.iter())
                        .fold(gaps(self.tracks, self.gap), |all, track| all + size(track));
                    if taken > most {
                        fr = all(self, most);
                    }
                    if taken.min(most) < least {
                        fr = all(self, least);
                    }
                }
                fr
            }
        };
        let (mut before, mut given) = (0.0, Length::ZERO);
        for track in &mut *self.tracks {
            let Some(factor) = track.flex() else {
                continue;
            };
            if factor * fr <= track.size.to_px() {
                continue;
            }
            before += factor * fr;
            let now = Length::from_px(before);
            track.size = track.size.max(now - given);
            given = now;
        }
    }

    /// §12.8: lets `auto` tracks take what is left.
    fn stretch(&mut self, space: Space) {
        let room = match space {
            Space::Known(room) => room,
            Space::Open { least, .. } => least,
            Space::Least | Space::Most => return,
        };
        let mut rest = room - self.total();
        let is_auto = |track: &&mut Track| track.most == Most::Auto;
        let mut left = self.tracks.iter_mut().filter(is_auto).count();
        if rest <= Length::ZERO {
            return;
        }
        for track in self.tracks.iter_mut().filter(is_auto) {
            let part = part_of(rest, left);
            track.size += part;
            rest -= part;
            left = left.saturating_sub(1);
        }
    }
}

/// §12.7.1: how many pixels 1fr is if some tracks fill a room.
fn one_fr(tracks: &[Track], gap: Length, room: Length) -> f64 {
    let mut rest = (room - gaps(tracks, gap)).to_px();
    let mut factors = 0.0;
    let mut flexible: Vec<(f64, f64)> = Vec::new();
    for track in tracks {
        let size = track.size.to_px();
        match track.flex() {
            Some(factor) => {
                factors += factor;
                flexible.push((factor, size));
            }
            None => rest -= size,
        }
    }
    // Those that are larger than their share keep their size. The one that needs the most
    // for each `fr` is the first to do so.
    let per_fr = |&(factor, size): &(f64, f64)| {
        if factor > 0.0 {
            size / factor
        } else {
            f64::INFINITY
        }
    };
    flexible.sort_by(|one, other| per_fr(other).total_cmp(&per_fr(one)));
    for (factor, size) in flexible {
        let fr = rest / f64::max(factors, 1.0);
        if factor * fr >= size {
            break;
        }
        rest -= size;
        factors = (factors - factor).max(0.0);
    }
    (rest / factors.max(1.0)).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(px: f64) -> Length {
        Length::from_px(px)
    }

    fn length(length: f64) -> Breadth {
        Breadth::Length(LengthPercentage::Sum {
            length,
            percent: None,
        })
    }

    fn need(tracks: Range<usize>, least: f64, min: f64, max: f64) -> Need {
        Need {
            tracks,
            least: px(least),
            min_content: px(min),
            max_content: px(max),
        }
    }

    fn sizes(tracks: &[TrackSize], needs: &[Need], gap: f64, space: Space) -> Vec<f64> {
        let mut tracks: Vec<Track> = tracks.iter().map(|size| Track::new(size, None)).collect();
        size(&mut tracks, needs, px(gap), space, true);
        tracks.iter().map(|track| track.size.to_px()).collect()
    }

    const AUTO: TrackSize = TrackSize::Breadth(Breadth::Auto);

    fn fr(factor: f64) -> TrackSize {
        TrackSize::Breadth(Breadth::Flex(factor))
    }

    #[test]
    fn auto_tracks_share_what_is_left() {
        let needs = [need(0..1, 10.0, 10.0, 30.0), need(1..2, 20.0, 20.0, 20.0)];
        let known = |room| sizes(&[AUTO, AUTO], &needs, 10.0, Space::Known(px(room)));
        assert_eq!(known(100.0), [50.0, 40.0]);
        assert_eq!(known(50.0), [20.0, 20.0]);
        assert_eq!(known(0.0), [10.0, 20.0]);
        assert_eq!(sizes(&[AUTO, AUTO], &needs, 0.0, Space::Most), [30.0, 20.0]);
        assert_eq!(
            sizes(&[AUTO, AUTO], &needs, 0.0, Space::Least),
            [10.0, 20.0]
        );
    }

    #[test]
    fn fr_shares_what_the_others_leave() {
        let fixed = TrackSize::Breadth(length(40.0));
        let tracks = [fixed, fr(1.0), fr(3.0)];
        let known = |needs: &[Need]| sizes(&tracks, needs, 0.0, Space::Known(px(200.0)));
        assert_eq!(known(&[]), [40.0, 40.0, 120.0]);
        // One that needs more than its share takes it from the others.
        assert_eq!(known(&[need(1..2, 70.0, 70.0, 70.0)]), [40.0, 70.0, 90.0]);
        // Less than 1fr together leaves something.
        let half = [fr(0.25), fr(0.25)];
        assert_eq!(
            sizes(&half, &[], 0.0, Space::Known(px(100.0))),
            [25.0, 25.0]
        );
    }

    #[test]
    fn fr_without_a_size_follows_the_largest_item() {
        let needs = [need(0..1, 0.0, 10.0, 30.0), need(1..2, 0.0, 10.0, 80.0)];
        let tracks = [fr(1.0), fr(2.0)];
        assert_eq!(sizes(&tracks, &needs, 0.0, Space::Most), [40.0, 80.0]);
        let open = |least, most| Space::Open {
            least: px(least),
            most: px(most),
        };
        assert_eq!(
            sizes(&tracks, &needs, 0.0, open(150.0, 500.0)),
            [50.0, 100.0]
        );
        assert_eq!(sizes(&tracks, &needs, 0.0, open(0.0, 60.0)), [20.0, 40.0]);
    }

    #[test]
    fn items_over_several_tracks() {
        let needs = [
            need(0..2, 100.0, 100.0, 100.0),
            need(0..1, 20.0, 20.0, 20.0),
        ];
        let known = |tracks: &[TrackSize]| sizes(tracks, &needs, 0.0, Space::Known(px(0.0)));
        // The first one has all that is in it, and the other one no limit yet.
        assert_eq!(known(&[AUTO, AUTO]), [20.0, 80.0]);
        let to_30 = TrackSize::MinMax(Breadth::Auto, length(30.0));
        assert_eq!(known(&[AUTO, to_30.clone()]), [70.0, 30.0]);
        // Those with a fixed size take none of it.
        let fixed = TrackSize::Breadth(length(50.0));
        assert_eq!(known(&[AUTO, fixed]), [50.0, 50.0]);
    }

    #[test]
    fn others_grow_before_a_limit_is_passed() {
        let needs = [need(0..1, 0.0, 0.0, 0.0), need(0..2, 90.0, 90.0, 90.0)];
        let max_content = Breadth::MaxContent;
        let tracks = [
            TrackSize::Breadth(max_content.clone()),
            TrackSize::MinMax(length(20.0), max_content),
        ];
        let known = Space::Known(px(0.0));
        assert_eq!(sizes(&tracks, &needs, 0.0, known), [0.0, 90.0]);
    }

    #[test]
    fn fr_of_less_than_one_only_takes_that_part() {
        let needs = [need(0..2, 100.0, 100.0, 100.0)];
        let known = Space::Known(px(0.0));
        // Half of it by weight, and the other half alike.
        assert_eq!(sizes(&[fr(0.1), fr(0.4)], &needs, 0.0, known), [35.0, 65.0]);
        assert_eq!(sizes(&[fr(1.0), fr(4.0)], &needs, 0.0, known), [20.0, 80.0]);
    }

    #[test]
    fn fit_content_ends_at_its_limit() {
        let needs = [need(0..1, 10.0, 10.0, 90.0)];
        let fit = |limit: f64| {
            let length = LengthPercentage::Sum {
                length: limit,
                percent: None,
            };
            let tracks = [TrackSize::FitContent(length)];
            sizes(&tracks, &needs, 0.0, Space::Known(px(500.0)))
        };
        assert_eq!(fit(50.0), [50.0]);
        assert_eq!(fit(200.0), [90.0]);
        assert_eq!(fit(5.0), [10.0]);
    }

    #[test]
    fn parts_add_up() {
        let sizes = sizes(
            &[fr(1.0), fr(1.0), fr(1.0)],
            &[],
            0.0,
            Space::Known(px(100.0)),
        );
        assert_eq!(sizes.iter().sum::<f64>(), 100.0);
    }
}
