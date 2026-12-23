//! What the shader draws on the smooth skin of a body: windows, shut lines, lamps and trim.
//! Lengths in metres in the frame of [`Body`], x forward and z above the road.
use super::body::Body;

/// Moves a feature that a body does not have away from the car.
const OFF: f32 = 90.0;

/// Leaning line: x at the window line, and metres along x for each metre above it.
#[derive(Clone, Copy)]
pub struct Edge {
    pub x: f32,
    pub lean: f32,
}
pub const fn edge(x: f32, lean: f32) -> Edge {
    Edge { x, lean }
}

pub struct Look {
    /// Front edge of the side windows, leaning back, and rear edge, leaning forward.
    pub side_window: [Edge; 2],
    /// Start and end along the body, like the two below.
    pub windscreen: [f32; 2],
    pub rear_window: [f32; 2],
    pub dark_roof: [f32; 2],
    /// Between the side windows. Pillars lean back.
    pub centre_pillar: Edge,
    pub rear_pillar: Option<Edge>,
    pub rear_pillar_half_width: f32,
    /// Shut lines of the side doors at the window line.
    pub front_door: f32,
    pub middle_door: Option<f32>,
    pub rear_door: f32,
    /// Height of the lower edge of the doors.
    pub door_bottom: f32,
    /// x of the door handles and their height.
    pub front_handle: f32,
    pub rear_handle: Option<f32>,
    pub handle_height: f32,
    pub bonnet_end: f32,
    pub head_lamp: HeadLamp,
    pub tail_lamp: TailLamp,
    /// Height of the seam below the tailgate.
    pub tailgate: f32,
    pub grille: Grille,
    pub corners: Corners,
    pub bed: Option<Bed>,
    pub window_line: f32,
    /// Height up to which the sill is black.
    pub sill: f32,
    /// Width of the dark ring around the wheel openings, or zero.
    pub cladding: f32,
    /// Height of the number plate.
    pub plate: f32,
}

pub struct HeadLamp {
    pub height: f32,
    pub half_height: f32,
    /// Distance of the inner end from the middle of the car.
    pub inner: f32,
}

pub struct TailLamp {
    pub height: f32,
    pub half_height: f32,
    /// One lamp at each corner instead of a bar across the whole width.
    pub upright: bool,
}

pub struct Grille {
    pub height: f32,
    pub half_height: f32,
    pub half_width: f32,
}

/// Outer ends of the front.
#[derive(Clone, Copy)]
pub enum Corners {
    Plain,
    /// Air ducts beside the grille.
    Ducts,
    /// Head lamps without visible cells.
    SmoothLamps,
}

/// Open cargo bed.
pub struct Bed {
    pub start: f32,
    pub end: f32,
    pub half_width: f32,
    /// x of the gap between the bed and the cabin.
    pub cab_gap: f32,
}

impl Look {
    /// Number of `vec4` entries in `Globals.style`.
    pub const ROWS: usize = 12;

    /// The numbers for the shader, in the order of `S_*` in `shader/globals.wgsl`.
    pub fn rows(&self, body: &Body) -> [[f32; 4]; Self::ROWS] {
        let [front, rear] = self.side_window;
        let (centre, back) = (
            self.centre_pillar,
            self.rear_pillar.unwrap_or(edge(OFF, 0.0)),
        );
        let middle_door = self.middle_door.unwrap_or(OFF);
        let rear_handle = self.rear_handle.unwrap_or(OFF);
        let (head, tail, grille) = (&self.head_lamp, &self.tail_lamp, &self.grille);
        let corners = match self.corners {
            Corners::Plain => 0.0,
            Corners::Ducts => 1.0,
            Corners::SmoothLamps => -1.0,
        };
        let upright = f32::from(u8::from(tail.upright));
        [
            [body.axle[0], body.axle[1], body.wheel_radius, body.arch],
            [front.x, front.lean, rear.x, rear.lean],
            [
                self.windscreen[0],
                self.windscreen[1],
                self.rear_window[0],
                self.rear_window[1],
            ],
            [centre.x, centre.lean, back.x, back.lean],
            [
                self.front_door,
                middle_door,
                self.rear_door,
                self.door_bottom,
            ],
            [head.height, head.half_height, head.inner, self.bonnet_end],
            [tail.height, tail.half_height, upright, self.tailgate],
            [
                grille.height,
                grille.half_height,
                grille.half_width,
                corners,
            ],
            match &self.bed {
                Some(b) => [b.start, b.end, b.half_width, b.cab_gap],
                None => [OFF, -OFF, 0.0, OFF],
            },
            [
                self.front_handle,
                rear_handle,
                self.handle_height,
                self.rear_pillar_half_width,
            ],
            [body.nose, body.tail, self.dark_roof[0], self.dark_roof[1]],
            [self.window_line, self.sill, self.cladding, self.plate],
        ]
    }
}
