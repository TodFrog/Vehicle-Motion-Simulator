//! Compares the pictures and the geometry of two versions.
//!
//! `VMS_SCENE_OUT=<folder>` writes them, `VMS_SCENE_BASE=<folder>` compares with earlier ones. Both
//! can be set; then `changes` shows in magenta which pixels differ. Compare only on one PC, because
//! the graphics card, its driver and the mathematics library of the system decide the last digit.
//!
//! `cargo test --release -p vms-desktop ::save_ -- --ignored --nocapture`
use super::offscreen::{read, save};
use std::{collections::BTreeSet, fs, path::PathBuf};

pub struct Album {
    name: &'static str,
    out: Option<PathBuf>,
    base: Option<PathBuf>,
    pictures: BTreeSet<String>,
    changed: Vec<String>,
}

impl Album {
    /// Each test has its own album, so a picture that is no longer made is noticed.
    pub fn new(name: &'static str) -> Self {
        let folder = |variable| std::env::var_os(variable).map(PathBuf::from);
        let (out, base) = (folder("VMS_SCENE_OUT"), folder("VMS_SCENE_BASE"));
        assert!(out.is_some() || base.is_some(), "see scene/tests/album.rs");
        Self {
            name,
            out,
            base,
            pictures: BTreeSet::new(),
            changed: Vec::new(),
        }
    }

    pub fn add(&mut self, name: &str, size: [u32; 2], pixels: &[u8]) {
        let file = format!("{name}.png");
        if let Some(out) = &self.out {
            save(&out.join(self.name).join(&file), size, pixels);
        }
        if let Some(base) = &self.base {
            let path = base.join(self.name).join(&file);
            let old = path.exists().then(|| read(&path));
            match old {
                None => self.changed.push(format!("{name} is new")),
                Some((old_size, _)) if old_size != size => {
                    self.changed.push(format!("{name} has another size"));
                }
                Some((_, old)) => {
                    if let Some((text, marked)) = difference(&old, pixels, size[0]) {
                        self.changed.push(format!("{name}: {text}"));
                        if let Some(out) = &self.out {
                            save(&out.join("changes").join(&file), size, &marked);
                        }
                    }
                }
            }
        }
        assert!(self.pictures.insert(file), "{name} twice");
    }

    /// Fails when anything differs from the earlier version.
    pub fn finish(mut self) {
        if let Some(base) = &self.base {
            for entry in fs::read_dir(base.join(self.name)).into_iter().flatten() {
                let file = entry.unwrap().file_name().into_string().unwrap();
                if !self.pictures.contains(&file) {
                    self.changed.push(format!("{file} is missing"));
                }
            }
        }
        let count = self.pictures.len();
        println!("{}: {count} pictures", self.name);
        for text in &self.changed {
            println!("  {text}");
        }
        let changed = self.changed.len();
        assert!(changed == 0, "{changed} pictures of {} differ", self.name);
    }
}

/// How many pixels differ, by how much and where, with a picture that marks them.
fn difference(old: &[u8], new: &[u8], width: u32) -> Option<(String, Vec<u8>)> {
    let (mut count, mut most) = (0, 0);
    let (mut low, mut high) = ([u32::MAX; 2], [0; 2]);
    let mut marked = Vec::with_capacity(new.len());
    let pixels = old.as_chunks::<4>().0.iter().zip(new.as_chunks::<4>().0);
    for (k, (a, b)) in (0..).zip(pixels) {
        if a == b {
            marked.extend(b.map(|v| v / 2 + 64));
            continue;
        }
        marked.extend([255, 0, 200, 255]);
        count += 1;
        let by = a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max();
        most = most.max(by.unwrap_or(0));
        for (k, v) in [k % width, k / width].into_iter().enumerate() {
            (low[k], high[k]) = (low[k].min(v), high[k].max(v));
        }
    }
    let ([left, top], [right, bottom]) = (low, high);
    let text = format!(
        "{count} pixels differ by up to {most} of 255, from {left},{top} to {right},{bottom}"
    );
    (count > 0).then_some((text, marked))
}

#[test]
fn a_changed_pixel_is_counted_and_located() {
    let old = [10; 4 * 6];
    assert!(difference(&old, &old, 3).is_none());
    let mut new = old;
    new[4 * 5 + 1] = 13;
    let (text, marked) = difference(&old, &new, 3).unwrap();
    assert_eq!(text, "1 pixels differ by up to 3 of 255, from 2,1 to 2,1");
    assert_eq!(marked[4 * 5..], [255, 0, 200, 255]);
}
