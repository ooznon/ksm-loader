// Port of USC Beatmap LineGraph (from https://github.com/m4saka/ksh, modified to USC's taste).
// A time -> value piecewise-linear graph with optional per-point curves and slam support.

use std::collections::BTreeMap;
use crate::objects::MapTime;

#[derive(Clone, Copy, Debug, Default)]
pub struct Point {
    /// (value at entry, value at exit) — unequal values represent a slam (instant jump)
    pub value: (f64, f64),
    /// bezier curve control values (a, b) in [0,1] — v2 feature
    pub curve: (f64, f64),
}

impl Point {
    pub fn new(val: f64) -> Self {
        Point { value: (val, val), curve: (0.0, 0.0) }
    }
    pub fn with_range(start: f64, end: f64) -> Self {
        Point { value: (start, end), curve: (0.0, 0.0) }
    }
    pub fn is_slam(&self) -> bool {
        self.value.0 != self.value.1
    }
}

#[derive(Clone, Debug)]
pub struct LineGraph {
    points: BTreeMap<MapTime, Point>,
    default: f64,
}

impl LineGraph {
    pub fn new(default: f64) -> Self {
        LineGraph { points: BTreeMap::new(), default }
    }

    /// Insert a simple point. If a point exists at `time`, its exit value is updated.
    pub fn insert(&mut self, time: MapTime, point: f64) {
        match self.points.get_mut(&time) {
            None => {
                self.points.insert(time, Point::new(point));
            }
            Some(p) => p.value.1 = point,
        }
    }

    /// Insert a point with explicit (entry, exit) values (slam-capable).
    pub fn insert_point(&mut self, time: MapTime, point: Point) {
        match self.points.get_mut(&time) {
            None => {
                self.points.insert(time, point);
            }
            Some(p) => p.value.1 = point.value.1,
        }
    }

    /// Set the curve parameters of the point at `time` (v2 `*_curve` options). Returns false if no point exists.
    pub fn set_curve(&mut self, time: MapTime, a: f64, b: f64) -> bool {
        match self.points.get_mut(&time) {
            Some(p) => {
                p.curve = (a, b);
                true
            }
            None => false,
        }
    }

    /// USC LineGraph::RangeSet — set graph to `value` for [begin, end), restoring surroundings.
    pub fn range_set(&mut self, begin: MapTime, end: MapTime, value: f64) {
        if begin >= end {
            return;
        }
        let begin_value = self.value_at(begin);
        let end_value = self.value_at(end);

        // USC erases lower_bound(begin)..upper_bound(end), i.e. keys in [begin, end]
        let doomed: Vec<MapTime> = self
            .points
            .range((std::ops::Bound::Included(begin), std::ops::Bound::Included(end)))
            .map(|(k, _)| *k)
            .collect();
        for k in doomed {
            self.points.remove(&k);
        }

        self.insert_point(begin, Point::with_range(begin_value, value));
        self.insert_point(end, Point::with_range(value, end_value));
    }

    /// USC LineGraph::RangeAdd — add `delta` to the graph over [begin, end).
    pub fn range_add(&mut self, begin: MapTime, end: MapTime, delta: f64) {
        if begin >= end {
            return;
        }
        let begin_value = self.value_at(begin);
        let end_value = self.value_at(end);

        let inner: Vec<MapTime> = self
            .points
            .range((std::ops::Bound::Excluded(begin), std::ops::Bound::Excluded(end)))
            .map(|(k, _)| *k)
            .collect();
        for k in inner {
            if let Some(p) = self.points.get_mut(&k) {
                p.value.0 += delta;
                p.value.1 += delta;
            }
        }

        self.insert_point(begin, Point::with_range(begin_value, begin_value + delta));

        if let Some(p) = self.points.get_mut(&end) {
            p.value.0 += delta;
        } else {
            self.insert_point(end, Point::with_range(end_value + delta, end_value));
        }
    }

    /// USC LineGraph::Extend — hold the previous value flat until `time`, return the extended value.
    pub fn extend(&mut self, time: MapTime) -> f64 {
        if self.points.is_empty() {
            self.insert(time, self.default);
            return self.default;
        }
        // upper_bound(time)
        let next = self.points.range((std::ops::Bound::Excluded(time), std::ops::Bound::Unbounded)).next().map(|(k, _)| *k);
        let prev = match next {
            None => *self.points.keys().next_back().unwrap(),
            Some(_) => {
                // predecessor (<= time): lower_bound - 1 style
                match self.points.range((std::ops::Bound::Unbounded, std::ops::Bound::Included(time))).next_back() {
                    Some((k, _)) => *k,
                    None => {
                        // before first point
                        let first = *self.points.keys().next().unwrap();
                        return self.points.get(&first).unwrap().value.0;
                    }
                }
            }
        };
        if prev == time {
            return self.points.get(&prev).unwrap().value.0;
        }
        let value = self.points.get(&prev).unwrap().value.1;
        self.insert(time, value);
        value
    }

    /// USC LineGraph::ValueAt — interpolated value at `time`.
    pub fn value_at(&self, time: MapTime) -> f64 {
        if self.points.is_empty() {
            return self.default;
        }
        // upper_bound
        let second = self.points.range((std::ops::Bound::Excluded(time), std::ops::Bound::Unbounded)).next();
        let (second_time, second_point) = match second {
            Some((k, p)) => (*k, *p),
            None => {
                // after last plot
                let last = *self.points.keys().next_back().unwrap();
                return self.points.get(&last).unwrap().value.1;
            }
        };
        if second_time <= time {
            return second_point.value.0;
        }
        // first = prev(second)
        let first = match self.points.range((std::ops::Bound::Unbounded, std::ops::Bound::Excluded(second_time))).next_back() {
            Some((k, p)) => (*k, *p),
            None => return second_point.value.0, // before first plot
        };
        let first_value = first.1.value.1;
        if first.0 == second_time {
            return second_point.value.0; // erratic case
        }
        let t = (time - first.0) as f64 / (second_time - first.0) as f64;
        first_value + (second_point.value.0 - first_value) * t
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }
    pub fn len(&self) -> usize {
        self.points.len()
    }
    pub fn iter(&self) -> impl Iterator<Item = (MapTime, &Point)> {
        self.points.iter().map(|(k, v)| (*k, v))
    }
    pub fn first_time(&self) -> Option<MapTime> {
        self.points.keys().next().copied()
    }
}
