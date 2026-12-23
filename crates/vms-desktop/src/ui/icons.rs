//! Icons drawn as lines, so that they stay sharp at every scaling of the screen.
use super::theme::*;
use eframe::egui::*;

pub fn app_icon() -> IconData {
    let width = 64;
    let mut rgba = Vec::new();
    for j in 0..width {
        for i in 0..width {
            let (x, y) = (i as f32 / 64., j as f32 / 64.);
            let ink = if (0.19..0.85).contains(&y)
                && (x - 0.5).abs() < 0.405 - (y - 0.19) * 0.615
                && ((x - 0.5).abs() > 0.19 - (y - 0.19) * 0.615 || x > 0.51 + (y - 0.19) * 0.55)
            {
                MINT
            } else {
                PANEL
            };
            rgba.extend(ink.to_array());
        }
    }
    IconData {
        rgba,
        width,
        height: width,
    }
}

#[derive(Clone, Copy)]
pub enum Icon {
    Folder,
    Save,
    Play,
    Pause,
    Back,
    Next,
    Car,
    Sliders,
    Road,
    Chart,
    Grid,
    Cpu,
    Close,
    File,
    History,
    Check,
    Reset,
    Arrow,
    Download,
    Repeat,
    Terminal,
}

pub fn icon(p: &Painter, center: Pos2, size: f32, c: Color32, i: Icon) {
    let xy = |x: f32, y: f32| center + vec2(x - 10., y - 10.) * (size / 20.);
    let stroke = Stroke::new((size / 13.).max(1.25), c);
    let path = |coords: &[(f32, f32)]| {
        p.add(Shape::line(
            coords.iter().map(|&(x, y)| xy(x, y)).collect(),
            stroke,
        ));
    };
    let square = |x: f32, y: f32, w: f32, h: f32| {
        p.rect_stroke(
            Rect::from_two_pos(xy(x, y), xy(x + w, y + h)),
            1.5,
            stroke,
            StrokeKind::Middle,
        );
    };
    let fill = |coords: &[(f32, f32)]| {
        p.add(Shape::convex_polygon(
            coords.iter().map(|&(x, y)| xy(x, y)).collect(),
            c,
            Stroke::NONE,
        ));
    };
    match i {
        Icon::Folder => {
            path(&[
                (1., 16.),
                (1., 4.),
                (7., 4.),
                (9., 6.),
                (17., 6.),
                (17., 9.),
            ]);
            path(&[(1., 16.), (4., 9.), (19., 9.), (16., 16.), (1., 16.)]);
        }
        Icon::Save => {
            path(&[
                (3., 18.),
                (3., 2.),
                (14., 2.),
                (18., 6.),
                (18., 18.),
                (3., 18.),
            ]);
            square(6., 11., 9., 7.);
            square(6., 2., 7., 5.);
        }
        Icon::Play => fill(&[(5., 2.), (18., 10.), (5., 18.)]),
        Icon::Pause => {
            for x in [4., 12.] {
                p.rect_filled(Rect::from_two_pos(xy(x, 3.), xy(x + 4., 17.)), 1., c);
            }
        }
        Icon::Back => {
            path(&[(3., 3.), (3., 17.)]);
            fill(&[(17., 3.), (6., 10.), (17., 17.)]);
        }
        Icon::Next => {
            path(&[(17., 3.), (17., 17.)]);
            fill(&[(3., 3.), (14., 10.), (3., 17.)]);
        }
        Icon::Car => {
            path(&[
                (2., 15.),
                (2., 10.),
                (5., 4.),
                (15., 4.),
                (18., 10.),
                (18., 15.),
                (2., 15.),
            ]);
            path(&[(3., 9.), (17., 9.)]);
            for x in [5., 15.] {
                path(&[(x - 1., 12.), (x + 1., 12.)]);
                path(&[(x, 15.), (x, 17.)]);
            }
        }
        Icon::Sliders => {
            for (x, y) in [(6., 4.), (13., 10.), (8., 16.)] {
                path(&[(2., y), (x - 2., y)]);
                path(&[(x + 2., y), (18., y)]);
                p.circle_stroke(xy(x, y), size / 10., stroke);
            }
        }
        Icon::Road => {
            path(&[(6., 2.), (2., 18.)]);
            path(&[(14., 2.), (18., 18.)]);
            for y in [3., 9., 15.] {
                path(&[(10., y), (10., y + 2.)]);
            }
        }
        Icon::Chart => path(&[
            (0., 11.),
            (4., 11.),
            (7., 4.),
            (11., 17.),
            (14., 8.),
            (16., 11.),
            (20., 11.),
        ]),
        Icon::Grid => {
            for x in [2., 11.] {
                for y in [2., 11.] {
                    square(x, y, 6.5, 6.5);
                }
            }
        }
        Icon::Cpu => {
            square(4., 4., 12., 12.);
            square(7., 7., 6., 6.);
            for s in [7., 13.] {
                for (a, b) in [(1., 4.), (16., 19.)] {
                    path(&[(s, a), (s, b)]);
                    path(&[(a, s), (b, s)]);
                }
            }
        }
        Icon::Close => {
            path(&[(5., 5.), (15., 15.)]);
            path(&[(15., 5.), (5., 15.)]);
        }
        Icon::File => {
            path(&[
                (4., 2.),
                (12., 2.),
                (16., 6.),
                (16., 18.),
                (4., 18.),
                (4., 2.),
            ]);
            path(&[(7., 10.), (13., 10.)]);
            path(&[(7., 14.), (12., 14.)]);
        }
        Icon::History => {
            p.circle_stroke(center, size * 0.41, stroke);
            path(&[(10., 5.), (10., 10.), (14., 12.)]);
        }
        Icon::Check => path(&[(3., 10.), (8., 15.), (17., 5.)]),
        Icon::Reset => {
            path(&[(3., 3.), (3., 8.), (9., 8.)]);
            p.add(Shape::line(
                (0..27)
                    .map(|j| {
                        let a = 3.55 + j as f32 * 0.21;
                        center + vec2(a.cos(), a.sin()) * size * 0.36
                    })
                    .collect(),
                stroke,
            ));
        }
        Icon::Arrow => path(&[(7., 4.), (13., 10.), (7., 16.)]),
        Icon::Download => {
            path(&[(10., 2.), (10., 13.)]);
            path(&[(5., 9.), (10., 14.), (15., 9.)]);
            path(&[(3., 14.), (3., 18.), (17., 18.), (17., 14.)]);
        }
        Icon::Repeat => {
            path(&[(2., 9.), (2., 5.), (16., 5.), (13., 2.)]);
            path(&[(18., 11.), (18., 15.), (4., 15.), (7., 18.)]);
        }
        Icon::Terminal => {
            path(&[(2., 4.), (8., 10.), (2., 16.)]);
            path(&[(10., 16.), (18., 16.)]);
        }
    }
}
