//! The list of the newest saved runs. Their folder may hold many, so no frame searches it.
use super::*;
use std::time::Instant;

#[derive(Default)]
pub struct History {
    pub runs: Vec<Listed>,
    /// When the search for the runs began. `None` before the first one.
    began: Option<Instant>,
}

impl History {
    /// Loading a run checks all of its files, this does not.
    pub fn read(root: &Path) -> Self {
        Self {
            began: Some(Instant::now()),
            runs: session::recent(root, 12),
        }
    }

    /// Reads the list on a thread of its own and asks for a frame that can show it.
    pub fn request(ctx: &egui::Context, root: &Path) -> Result<mpsc::Receiver<Self>, String> {
        let (tx, rx) = mpsc::channel();
        let (ctx, root) = (ctx.clone(), root.to_owned());
        std::thread::Builder::new()
            .name("vms-history".into())
            .spawn(move || {
                let _ = tx.send(Self::read(&root));
                ctx.request_repaint();
            })
            .map_err(|e| e.to_string())?;
        Ok(rx)
    }

    /// Takes over a list, unless its search began before the one for the present list.
    pub fn renew(&mut self, list: Self) {
        if self.began <= list.began {
            *self = list;
        }
    }
}
