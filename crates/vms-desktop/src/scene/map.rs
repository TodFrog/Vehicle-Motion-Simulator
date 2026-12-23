//! Turns a road map into the few numbers per straight piece that the shader needs.
//!
//! Built once per map. Every piece becomes one instance, and the shader finds edges, lanes and
//! arrows from it, so nothing is rebuilt between frames. This only draws: the vehicle model knows
//! neither these roads nor the grass beside them.
use std::collections::HashMap;
use vms_lab::map::{Map, Road};

/// One straight piece of a road surface: both ends, half width, and 1 for each end that is cut
/// square instead of round.
pub type Piece = [f32; 8];
/// Lane lines along one straight piece: both ends; first and last distance and the slope of the cut
/// at each; distance along the road, then the clear stretch around it; signed lane count, negative
/// when one-way; half width.
pub type Mark = [f32; 16];

/// Pieces in one square of the map, so distant ones can be left out.
#[derive(Clone, Debug)]
pub struct Cell {
    pub pieces: std::ops::Range<u32>,
    pub marks: std::ops::Range<u32>,
    /// Lowest x and y, highest x and y.
    pub area: [f32; 4],
}

#[derive(Default)]
pub struct Layout {
    pub pieces: Vec<Piece>,
    pub marks: Vec<Mark>,
    pub cells: Vec<Cell>,
}

/// Side of a `Cell`, m.
const CELL: f64 = 256.0;
/// The pattern of lines and arrows repeats after this distance, m. Must be a multiple of the
/// periods in `fs_mark`.
const PATTERN: f64 = 240.0;
/// Lines end this far before the edge of a crossing road, m.
const MARGIN: f64 = 1.0;
/// A shorter stretch between two crossings gets no lines, m.
const SHORT: f64 = 4.0;
/// Pairs of pieces compared at most. Real maps stay far below. Where roads are piled up beyond any
/// real map, lines may run through the remaining crossings instead of stopping the interface.
const MOST_PAIRS: usize = 6_000_000;
/// Pieces of lines at most, 32 MB for the graphics card. The remaining roads keep only their edges.
const MOST_MARKS: usize = 500_000;

struct Segment {
    road: u32,
    from: [f64; 2],
    /// Unit vector along the piece.
    dir: [f64; 2],
    length: f64,
    half: f64,
    /// Distance along the road at `from`.
    station: f64,
}

impl Segment {
    fn at(&self, along: f64) -> [f64; 2] {
        [0, 1].map(|k| self.from[k] + self.dir[k] * along)
    }

    /// Distances along this piece that lie within `radius` of another one.
    fn within(&self, other: &Self, radius: f64) -> Option<[f64; 2]> {
        let d = [self.from[0] - other.from[0], self.from[1] - other.from[1]];
        let turn = |v: [f64; 2]| {
            let e = other.dir;
            [v[0] * e[0] + v[1] * e[1], v[1] * e[0] - v[0] * e[1]]
        };
        let (p, v) = (turn(d), turn(self.dir));
        let mut out = [f64::INFINITY, f64::NEG_INFINITY];
        let mut add = |low: f64, high: f64| {
            let (low, high) = (low.max(0.0), high.min(self.length));
            if low <= high {
                out = [out[0].min(low), out[1].max(high)];
            }
        };
        // The area is convex, so the parts inside the box and both round ends join up.
        let slab = |p: f64, v: f64, low: f64, high: f64| {
            if v.abs() < 1e-9 {
                let inside = (low..=high).contains(&p);
                return if inside {
                    [f64::NEG_INFINITY, f64::INFINITY]
                } else {
                    [f64::INFINITY, f64::NEG_INFINITY]
                };
            }
            let (a, b) = ((low - p) / v, (high - p) / v);
            [a.min(b), a.max(b)]
        };
        let (along, across) = (
            slab(p[0], v[0], 0.0, other.length),
            slab(p[1], v[1], -radius, radius),
        );
        add(along[0].max(across[0]), along[1].min(across[1]));
        for end in [0.0, other.length] {
            let x = p[0] - end;
            let middle = -(x * v[0] + p[1] * v[1]);
            let rest = radius * radius - (x * x + p[1] * p[1] - middle * middle);
            if rest >= 0.0 {
                add(middle - rest.sqrt(), middle + rest.sqrt());
            }
        }
        (out[0] <= out[1]).then_some(out)
    }
}

/// Pieces by the squares they reach into.
struct Grid {
    side: f64,
    entries: Vec<(u64, u32)>,
    first: HashMap<u64, u32>,
}

impl Grid {
    fn key(x: i64, y: i64) -> u64 {
        ((x + (1 << 31)) as u64) << 32 | (y + (1 << 31)) as u64
    }

    /// Squares touched by a piece that is `room` wide to each side.
    fn squares(side: f64, s: &Segment, room: f64, mut each: impl FnMut(u64)) {
        let steps = (s.length / side).ceil().max(1.0) as usize;
        for k in 0..steps {
            let part = |k: usize| s.at(s.length * k as f64 / steps as f64);
            let (a, b) = (part(k), part(k + 1));
            let span = |i: usize| {
                let low = ((a[i].min(b[i]) - room) / side).floor() as i64;
                low..=((a[i].max(b[i]) + room) / side).floor() as i64
            };
            for x in span(0) {
                span(1).for_each(|y| each(Self::key(x, y)));
            }
        }
    }

    fn new(segments: &[Segment]) -> Self {
        let total: f64 = segments.iter().map(|s| s.length).sum();
        let side = (total / 100_000.0).max(32.0);
        let mut entries = Vec::new();
        for (k, s) in segments.iter().enumerate() {
            Self::squares(side, s, s.half + MARGIN + SKEW, |key| {
                entries.push((key, k as u32));
            });
        }
        entries.sort_unstable();
        entries.dedup();
        let mut first = HashMap::new();
        for (k, e) in entries.iter().enumerate() {
            first.entry(e.0).or_insert(k as u32);
        }
        Self {
            side,
            entries,
            first,
        }
    }

    fn near(&self, key: u64) -> impl Iterator<Item = u32> {
        let from = self
            .first
            .get(&key)
            .map_or(self.entries.len(), |k| *k as usize);
        let same = self.entries[from..].iter().take_while(move |e| e.0 == key);
        same.map(|e| e.1)
    }
}

/// Most that a line ends earlier because the other road crosses at an angle, m.
const SKEW: f64 = 3.0;

/// First or last point of a road with the direction into the road.
struct End {
    road: u32,
    at: [f64; 2],
    inward: [f64; 2],
}

/// Where another road carries on in nearly the same direction, by both road numbers. Imported roads
/// are often split at such points, which are no crossings.
fn continued(ends: &[End]) -> HashMap<(u32, u32), Vec<[f64; 2]>> {
    let square = |p: [f64; 2]| p.map(|v| v.floor() as i64);
    let mut places: HashMap<[i64; 2], Vec<usize>> = HashMap::new();
    for (k, end) in ends.iter().enumerate() {
        places.entry(square(end.at)).or_default().push(k);
    }
    let mut out: HashMap<_, Vec<_>> = HashMap::new();
    for a in ends {
        let [x, y] = square(a.at);
        for k in (-1..=1).flat_map(|i| (-1..=1).map(move |j| [x + i, y + j])) {
            // More roads than this never meet at one point; the limit keeps bad data cheap.
            for b in places
                .get(&k)
                .into_iter()
                .flatten()
                .take(64)
                .map(|&k| &ends[k])
            {
                let apart = (a.at[0] - b.at[0]).hypot(a.at[1] - b.at[1]);
                let along = a.inward[0] * b.inward[0] + a.inward[1] * b.inward[1];
                if a.road != b.road && apart < 0.5 && along < -0.87 {
                    out.entry((a.road, b.road)).or_default().push(a.at);
                }
            }
        }
    }
    out
}

/// What the crossings of all roads leave over.
struct Crossings {
    /// Stretches of every road inside another one.
    blocked: Vec<Vec<[f64; 2]>>,
    /// Whether another road covers the first and the last point of every road.
    joined: Vec<[bool; 2]>,
}

fn crossings(roads: &[&Road], segments: &[Segment], first: &[usize]) -> Crossings {
    let mut out = Crossings {
        blocked: vec![Vec::new(); roads.len()],
        joined: vec![[false; 2]; roads.len()],
    };
    let ends: Vec<End> = (0..roads.len())
        .flat_map(|k| {
            let (a, b) = (&segments[first[k]], &segments[first[k + 1] - 1]);
            let end = |at, inward| End {
                road: k as u32,
                at,
                inward,
            };
            [end(a.from, a.dir), end(b.at(b.length), b.dir.map(|v| -v))]
        })
        .collect();
    let continued = continued(&ends);
    let grid = Grid::new(segments);
    let mut seen = vec![u32::MAX; segments.len()];
    let mut pairs = 0;
    for (k, a) in segments.iter().enumerate() {
        let own = first[a.road as usize]..first[a.road as usize + 1];
        let last = &segments[own.end - 1];
        let whole = last.station + last.length;
        let (start, end) = (&segments[own.start], last.at(last.length));
        let mut squares = Vec::new();
        Grid::squares(grid.side, a, 0.0, |key| squares.push(key));
        squares.dedup();
        for j in squares.into_iter().flat_map(|key| grid.near(key)) {
            let b = &segments[j as usize];
            if std::mem::replace(&mut seen[j as usize], k as u32) == k as u32 || j as usize == k {
                continue;
            }
            pairs += 1;
            if pairs > MOST_PAIRS {
                return out;
            }
            if a.road != b.road {
                for (end, at) in [(0, 0.0), (1, a.length)] {
                    if k == [own.start, own.end - 1][end] && !out.joined[a.road as usize][end] {
                        let covered = a.within(b, b.half).is_some_and(|w| {
                            // The reached stretch has to include the end itself.
                            (w[0] - at).abs() < 1e-6 || (w[1] - at).abs() < 1e-6
                        });
                        out.joined[a.road as usize][end] = covered;
                    }
                }
            }
            let cos = (a.dir[0] * b.dir[0] + a.dir[1] * b.dir[1]).abs();
            let radius = b.half + MARGIN + (0.5 * a.half * cos).min(SKEW);
            let Some(reach) = a.within(b, radius) else {
                continue;
            };
            if a.road == b.road {
                // Only a road that comes back to itself crosses itself. A bend only touches itself.
                let middle = |s: &Segment, w: [f64; 2]| s.station + w[0].midpoint(w[1]);
                let other = b.within(a, radius).unwrap_or([0.0, b.length]);
                let apart = (middle(a, reach) - middle(b, other)).abs();
                let ring = (0..2).all(|i| (start.from[i] - end[i]).abs() < 0.01);
                let apart = if ring {
                    apart.min(whole - apart)
                } else {
                    apart
                };
                if apart < 6.0 * a.half + 10.0 {
                    continue;
                }
            }
            let same = continued.get(&(a.road, b.road)).is_some_and(|points| {
                points.iter().any(|p| {
                    reach.iter().all(|&along| {
                        let q = a.at(along);
                        (q[0] - p[0]).hypot(q[1] - p[1]) < radius + 5.0
                    })
                })
            });
            if !same {
                out.blocked[a.road as usize].push(reach.map(|along| a.station + along));
            }
        }
    }
    out
}

/// Stretches of a road of this length outside the blocked ones.
fn clear(blocked: &mut [[f64; 2]], whole: f64) -> Vec<[f64; 2]> {
    blocked.sort_unstable_by(|a, b| a[0].total_cmp(&b[0]));
    let mut out = Vec::new();
    let mut from = 0.0;
    for [low, high] in blocked.iter().copied().chain([[whole, whole]]) {
        if low - from >= SHORT || (low - from > 0.5 && from == 0.0 && low == whole) {
            out.push([from, low]);
        }
        from = from.max(high);
    }
    out
}

/// Turn from one direction to another, rad, positive to the left.
fn turn(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] * b[1] - a[1] * b[0]).atan2(a[0] * b[0] + a[1] * b[1])
}

impl Layout {
    /// `map` has to be valid.
    pub fn new(map: &Map) -> Self {
        let roads: Vec<&Road> = map.roads.iter().collect();
        let mut segments = Vec::new();
        let mut first = vec![0];
        for (k, road) in roads.iter().enumerate() {
            let mut station = 0.0;
            for w in road.centerline.windows(2) {
                let d = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
                let length = d[0].hypot(d[1]);
                segments.push(Segment {
                    road: k as u32,
                    from: w[0],
                    dir: d.map(|v| v / length),
                    length,
                    half: 0.5 * road.width_m,
                    station,
                });
                station += length;
            }
            first.push(segments.len());
        }
        if segments.is_empty() {
            return Self::default();
        }
        let mut found = crossings(&roads, &segments, &first);
        let mut pieces = Vec::with_capacity(segments.len());
        let mut marks = Vec::with_capacity(segments.len());
        for (k, road) in roads.iter().enumerate() {
            let own = &segments[first[k]..first[k + 1]];
            let ring = {
                let (a, b) = (
                    own[0].from,
                    own[own.len() - 1].at(own[own.len() - 1].length),
                );
                (a[0] - b[0]).hypot(a[1] - b[1]) < 0.01
            };
            for (i, s) in own.iter().enumerate() {
                let [joined, ended] = found.joined[k].map(|j| j || ring);
                let to = s.at(s.length);
                let flat = |square: bool| f32::from(u8::from(square));
                let piece = [
                    s.from[0] as f32,
                    s.from[1] as f32,
                    to[0] as f32,
                    to[1] as f32,
                    s.half as f32,
                    flat(i == 0 && !joined),
                    flat(i + 1 == own.len() && !ended),
                    0.0,
                ];
                pieces.push((s, piece));
            }
            if road.lanes < 2 && !road.one_way {
                continue;
            }
            // Lines of neighbouring pieces meet on the bisector. Sharp corners keep a short cut.
            let slope = |i: usize| {
                if i == 0 || i == own.len() {
                    return 0.0;
                }
                (0.5 * turn(own[i - 1].dir, own[i].dir))
                    .tan()
                    .clamp(-1.5, 1.5)
            };
            let whole = own[own.len() - 1].station + own[own.len() - 1].length;
            for [low, high] in clear(&mut found.blocked[k], whole) {
                let base = (low / PATTERN).floor() * PATTERN;
                let start = own.partition_point(|s| s.station + s.length <= low);
                for (i, s) in own.iter().enumerate().skip(start) {
                    if s.station >= high || marks.len() >= MOST_MARKS {
                        break;
                    }
                    let from = (low - s.station).max(0.0);
                    let to = (high - s.station).min(s.length);
                    let end = s.at(s.length);
                    let lanes = f64::from(road.lanes);
                    let mark = [
                        s.from[0],
                        s.from[1],
                        end[0],
                        end[1],
                        from,
                        to,
                        if from > 0.0 { 0.0 } else { slope(i) },
                        if to < s.length { 0.0 } else { slope(i + 1) },
                        s.station - base,
                        low - base,
                        high - base,
                        if road.one_way { -lanes } else { lanes },
                        s.half,
                        0.0,
                        0.0,
                        0.0,
                    ];
                    marks.push((s, mark.map(|v| v as f32)));
                }
            }
        }
        Self::sorted(pieces, marks)
    }

    /// Orders everything by square, so each one is a single range of both lists.
    fn sorted(mut pieces: Vec<(&Segment, Piece)>, mut marks: Vec<(&Segment, Mark)>) -> Self {
        let square = |s: &Segment| s.at(0.5 * s.length).map(|v| (v / CELL).floor() as i32);
        pieces.sort_by_cached_key(|p| square(p.0));
        marks.sort_by_cached_key(|m| square(m.0));
        let mut cells = Vec::new();
        let (mut p, mut m) = (0, 0);
        while p < pieces.len() {
            let here = square(pieces[p].0);
            let (first, start) = (p, m);
            let mut area = [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ];
            while p < pieces.len() && square(pieces[p].0) == here {
                let s = pieces[p].0;
                for at in [s.from, s.at(s.length)] {
                    for i in 0..2 {
                        area[i] = area[i].min(at[i] - s.half - 1.0);
                        area[i + 2] = area[i + 2].max(at[i] + s.half + 1.0);
                    }
                }
                p += 1;
            }
            // Every line belongs to a piece, so no square has lines alone.
            while m < marks.len() && square(marks[m].0) == here {
                m += 1;
            }
            cells.push(Cell {
                pieces: first as u32..p as u32,
                marks: start as u32..m as u32,
                area: area.map(|v| v as f32),
            });
        }
        Self {
            pieces: pieces.into_iter().map(|p| p.1).collect(),
            marks: marks.into_iter().map(|m| m.1).collect(),
            cells,
        }
    }
}

/// Ranges of pieces and of lines in the squares near a place, joined where they touch.
pub fn near(cells: &[Cell], [x, y]: [f32; 2], reach: f32) -> [Vec<std::ops::Range<u32>>; 2] {
    let mut out = [Vec::<std::ops::Range<u32>>::new(), Vec::new()];
    for cell in cells {
        let [x0, y0, x1, y1] = cell.area;
        let away = (x0 - x)
            .max(x - x1)
            .max(0.0)
            .hypot((y0 - y).max(y - y1).max(0.0));
        if away > reach {
            continue;
        }
        for (list, range) in out.iter_mut().zip([&cell.pieces, &cell.marks]) {
            match list.last_mut() {
                _ if range.is_empty() => {}
                Some(last) if last.end == range.start => last.end = range.end,
                _ => list.push(range.clone()),
            }
        }
    }
    out
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use vms_lab::map::{MAX_OBSTACLES, MAX_POINTS, MAX_ROADS, Obstacle, ObstacleKind};

    pub fn road(id: &str, points: &[[f64; 2]], lanes: u8, one_way: bool) -> Road {
        Road {
            id: id.into(),
            name: String::new(),
            centerline: points.to_vec(),
            width_m: 3.5 * f64::from(lanes),
            lanes,
            one_way,
        }
    }

    pub fn map(roads: Vec<Road>) -> Map {
        let map = Map {
            roads,
            ..Map::default()
        };
        map.validate().unwrap();
        map
    }

    /// As large as the format allows: a town of slightly winding streets.
    pub fn largest() -> Map {
        let each = MAX_POINTS / MAX_ROADS;
        let side = 64;
        let roads = (0..MAX_ROADS).map(|k| {
            let (i, j) = ((k / 2 % side) as f64, (k / 2 / side) as f64);
            let points: Vec<_> = (0..each)
                .map(|n| {
                    let along = n as f64 * 9.0 - 40.0;
                    let across = 2.0 * (n as f64 * 0.8).sin();
                    let [x, y] = if k % 2 == 0 {
                        [along, across]
                    } else {
                        [across, along]
                    };
                    [x + (i - 10.0) * 100.0, y + (j - 16.0) * 100.0]
                })
                .collect();
            road(&format!("r{k}"), &points, 1 + (k % 4) as u8, k % 5 == 0)
        });
        let mut map = map(roads.collect());
        map.obstacles = (0..MAX_OBSTACLES)
            .map(|k| {
                let at = [15.0 + (k % 16) as f64 * 7.0, (k / 16) as f64 * 6.0 - 22.0];
                let mut o = Obstacle::new(format!("o{k}"), ObstacleKind::ALL[k % 5], at);
                o.yaw_deg = k as f64 * 2.5;
                o
            })
            .collect();
        map.validate().unwrap();
        map
    }

    /// Clear stretches along x of the lines whose road starts at (-50, 0).
    fn lines(layout: &Layout) -> Vec<[f32; 2]> {
        let mut out: Vec<_> = layout
            .marks
            .iter()
            .filter(|m| m[1] == 0.0 && m[3] == 0.0)
            .map(|m| [m[0] + m[4], m[0] + m[5]])
            .collect();
        out.sort_by(|a, b| a[0].total_cmp(&b[0]));
        out
    }

    #[test]
    fn lines_stop_at_crossings_and_not_where_a_road_carries_on() {
        let main = road("a", &[[-50.0, 0.0], [50.0, 0.0]], 2, false);
        assert_eq!(
            lines(&Layout::new(&map(vec![main.clone()]))),
            [[-50.0, 50.0]]
        );

        let cross = road("b", &[[0.0, -40.0], [0.0, 40.0]], 2, false);
        let layout = Layout::new(&map(vec![main.clone(), cross]));
        assert_eq!(lines(&layout), [[-50.0, -4.5], [4.5, 50.0]]);

        // A side road that only touches the middle of the main road
        let side = road("b", &[[0.0, 0.0], [0.0, 40.0]], 2, false);
        let layout = Layout::new(&map(vec![main.clone(), side]));
        assert_eq!(lines(&layout), [[-50.0, -4.5], [4.5, 50.0]]);

        // One street in two parts, then with a side road at the same point
        let next = road("b", &[[50.0, 0.0], [90.0, 0.0]], 2, false);
        let layout = Layout::new(&map(vec![main.clone(), next.clone()]));
        assert_eq!(lines(&layout), [[-50.0, 50.0], [50.0, 90.0]]);
        let side = road("c", &[[50.0, 0.0], [50.0, 40.0]], 2, false);
        let layout = Layout::new(&map(vec![main.clone(), next, side]));
        assert_eq!(lines(&layout), [[-50.0, 45.5], [54.5, 90.0]]);

        // Parallel streets do not block each other.
        let beside = road("b", &[[-50.0, 9.0], [50.0, 9.0]], 2, false);
        let layout = Layout::new(&map(vec![main, beside]));
        assert_eq!(lines(&layout), [[-50.0, 50.0]]);
    }

    #[test]
    fn a_road_crosses_itself_only_when_it_comes_back() {
        let bend: Vec<_> = (0..=30)
            .map(|k| f64::from(k) * 0.1)
            .map(|a| [12.0 * a.sin(), 12.0 - 12.0 * a.cos()])
            .collect();
        let layout = Layout::new(&map(vec![road("a", &bend, 2, false)]));
        assert_eq!(layout.marks.len(), bend.len() - 1);
        let lengths = |l: &Layout| l.marks.iter().map(|m| m[5] - m[4]).sum::<f32>();
        assert!((lengths(&layout) - 36.0).abs() < 0.1);
        let eight = [
            [-60.0, 0.0],
            [60.0, 0.0],
            [60.0, 60.0],
            [0.0, 60.0],
            [0.0, -60.0],
        ];
        let layout = Layout::new(&map(vec![road("a", &eight, 2, false)]));
        assert!((lengths(&layout) - (360.0 - 18.0)).abs() < 0.1);
    }

    #[test]
    fn free_ends_are_square_and_joined_ones_are_round() {
        let main = road("a", &[[-50.0, 0.0], [0.0, 0.0], [50.0, 0.0]], 2, false);
        let side = road("b", &[[10.0, 0.0], [10.0, 40.0]], 2, false);
        let layout = Layout::new(&map(vec![main, side]));
        let ends = |x: f32, y: f32| {
            let same = |p: &&Piece| p[0] == x && p[1] == y;
            let p = layout.pieces.iter().find(same).unwrap();
            [p[5], p[6]]
        };
        assert_eq!(ends(-50.0, 0.0), [1.0, 0.0]);
        assert_eq!(ends(0.0, 0.0), [0.0, 1.0]);
        assert_eq!(ends(10.0, 0.0), [0.0, 1.0]);
        // A closed road has no end.
        let ring = [[0.0, 0.0], [30.0, 0.0], [30.0, 30.0], [0.0, 0.0]];
        let layout = Layout::new(&map(vec![road("a", &ring, 1, true)]));
        assert!(layout.pieces.iter().all(|p| p[5..7] == [0.0, 0.0]));
    }

    #[test]
    fn squares_hold_every_piece_once_and_far_ones_are_left_out() {
        let layout = Layout::new(&largest());
        assert_eq!(
            layout.pieces.len(),
            MAX_ROADS * (MAX_POINTS / MAX_ROADS - 1)
        );
        let (mut p, mut m) = (0, 0);
        for cell in &layout.cells {
            assert_eq!((cell.pieces.start, cell.marks.start), (p, m));
            (p, m) = (cell.pieces.end, cell.marks.end);
        }
        assert_eq!(p as usize, layout.pieces.len());
        assert_eq!(m as usize, layout.marks.len());
        assert!(layout.marks.iter().flatten().all(|v| v.is_finite()));
        let count = |r: &[std::ops::Range<u32>]| r.iter().map(|r| r.len()).sum::<usize>();
        let [all, _] = near(&layout.cells, [0.0, 0.0], 1e6);
        assert_eq!(count(&all), layout.pieces.len());
        let [some, _] = near(&layout.cells, [0.0, 0.0], 300.0);
        assert!(count(&some) > 0 && count(&some) < layout.pieces.len() / 4);
        // Nothing in reach is missing.
        let kept = |k: u32| some.iter().any(|r| r.contains(&k));
        for (k, s) in layout.pieces.iter().enumerate() {
            assert!(kept(k as u32) || s[0].hypot(s[1]) > 300.0);
        }
    }

    /// Extreme but valid maps end in bounded time and give finite numbers.
    #[test]
    fn piled_up_and_endless_roads_stay_bounded() {
        let far = 20_000.0;
        let long = (0..MAX_ROADS).map(|k| {
            let y = k as f64 * 9.0 - 18_000.0;
            let points = if k % 2 == 0 {
                [[-far, y], [far, y]]
            } else {
                [[y, -far], [y, far]]
            };
            road(&format!("r{k}"), &points, 2, false)
        });
        let heap = (0..MAX_ROADS).map(|k| {
            let a = k as f64;
            let points: Vec<_> = (0..12)
                .map(|n| {
                    [
                        20.0 * (a + f64::from(n)).sin(),
                        20.0 * (a * 1.7 - f64::from(n)).cos(),
                    ]
                })
                .collect();
            road(&format!("r{k}"), &points, 16, false)
        });
        for roads in [long.collect(), heap.collect::<Vec<_>>()] {
            let start = std::time::Instant::now();
            let layout = Layout::new(&map(roads));
            eprintln!("{} lines in {:?}", layout.marks.len(), start.elapsed());
            assert!(start.elapsed().as_secs_f64() < 20.0);
            assert!(layout.marks.len() <= MOST_MARKS);
            assert!(layout.marks.iter().flatten().all(|v| v.is_finite()));
            assert!(layout.pieces.iter().flatten().all(|v| v.is_finite()));
        }
        assert!(Layout::new(&Map::default()).cells.is_empty());
    }
}
