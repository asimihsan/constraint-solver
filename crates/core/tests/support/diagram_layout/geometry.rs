// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![expect(
    unreachable_pub,
    reason = "shared integration-test support is imported by its parent module"
)]

#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Ord, PartialOrd)]
pub struct Point {
    pub x: i64,
    pub y: i64,
}

#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct Rect {
    pub x: i64,
    pub y: i64,
    pub width: i64,
    pub height: i64,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct Segment {
    pub start: Point,
    pub end: Point,
}

impl Point {
    pub const fn new(x: i64, y: i64) -> Self {
        Self { x, y }
    }

    pub fn manhattan_distance(self, other: Self) -> i64 {
        abs_diff_i64(self.x, other.x).saturating_add(abs_diff_i64(self.y, other.y))
    }
}

impl Rect {
    pub const fn new(x: i64, y: i64, width: i64, height: i64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub const fn right(self) -> i64 {
        self.x + self.width
    }

    pub const fn bottom(self) -> i64 {
        self.y + self.height
    }

    pub const fn center(self) -> Point {
        Point::new(
            self.x + self.width.div_euclid(2),
            self.y + self.height.div_euclid(2),
        )
    }

    pub const fn area(self) -> i64 {
        self.width * self.height
    }

    pub const fn contains_point(self, point: Point) -> bool {
        point.x >= self.x
            && point.x <= self.right()
            && point.y >= self.y
            && point.y <= self.bottom()
    }

    pub const fn contains_rect(self, rect: Self) -> bool {
        rect.x >= self.x
            && rect.right() <= self.right()
            && rect.y >= self.y
            && rect.bottom() <= self.bottom()
    }

    pub const fn overlaps(self, other: Self) -> bool {
        self.x < other.right()
            && self.right() > other.x
            && self.y < other.bottom()
            && self.bottom() > other.y
    }

    pub const fn interior_contains_point(self, point: Point) -> bool {
        point.x > self.x && point.x < self.right() && point.y > self.y && point.y < self.bottom()
    }
}

impl Segment {
    pub const fn new(start: Point, end: Point) -> Self {
        Self { start, end }
    }

    pub const fn horizontal(self) -> bool {
        self.start.y == self.end.y
    }

    pub const fn vertical(self) -> bool {
        self.start.x == self.end.x
    }

    pub const fn orthogonal(self) -> bool {
        self.horizontal() || self.vertical()
    }

    pub fn length(self) -> i64 {
        self.start.manhattan_distance(self.end)
    }

    pub fn intersects_rect_interior(self, rect: Rect) -> bool {
        if self.horizontal() {
            let y = self.start.y;
            let min_x = self.start.x.min(self.end.x);
            let max_x = self.start.x.max(self.end.x);
            return y > rect.y && y < rect.bottom() && min_x < rect.right() && max_x > rect.x;
        }
        if self.vertical() {
            let x = self.start.x;
            let min_y = self.start.y.min(self.end.y);
            let max_y = self.start.y.max(self.end.y);
            return x > rect.x && x < rect.right() && min_y < rect.bottom() && max_y > rect.y;
        }
        rect.interior_contains_point(self.start) || rect.interior_contains_point(self.end)
    }

    pub fn crosses(self, other: Self) -> bool {
        if self.horizontal() && other.vertical() {
            return perpendicular_crosses(self, other);
        }
        if self.vertical() && other.horizontal() {
            return perpendicular_crosses(other, self);
        }
        false
    }
}

pub fn bounding_rect(rects: &[Rect]) -> Option<Rect> {
    let first = rects.first()?;
    let mut left = first.x;
    let mut top = first.y;
    let mut right = first.right();
    let mut bottom = first.bottom();
    for rect in rects.iter().skip(1) {
        left = left.min(rect.x);
        top = top.min(rect.y);
        right = right.max(rect.right());
        bottom = bottom.max(rect.bottom());
    }
    Some(Rect::new(left, top, right - left, bottom - top))
}

fn perpendicular_crosses(horizontal: Segment, vertical: Segment) -> bool {
    let min_x = horizontal.start.x.min(horizontal.end.x);
    let max_x = horizontal.start.x.max(horizontal.end.x);
    let min_y = vertical.start.y.min(vertical.end.y);
    let max_y = vertical.start.y.max(vertical.end.y);
    vertical.start.x > min_x
        && vertical.start.x < max_x
        && horizontal.start.y > min_y
        && horizontal.start.y < max_y
}

pub fn abs_diff_i64(left: i64, right: i64) -> i64 {
    i64::try_from(left.abs_diff(right)).unwrap_or(i64::MAX)
}
