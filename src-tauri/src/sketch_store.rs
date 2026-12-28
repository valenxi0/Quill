//! Saved Sketch screenshots, in `%LOCALAPPDATA%\Quill\Sketches`, one folder
//! per Sketch. The retention setting applies to all saved Sketches.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use quill_core::settings::{SketchPaste, SketchRetention};
use quill_core::sketch::{clock, render::{encode_png, Renderer}, Image, Moment};
use quill_core::speech::SAMPLE_RATE;

fn keep(retention: SketchRetention) -> Duration {
    let hours = match retention {
        SketchRetention::Hour => 1,
        SketchRetention::Day => 24,
        SketchRetention::Week => 168,
    };
    Duration::from_secs(hours * 3600)
}

/// One image to paste and save.
pub struct Shot {
    pub name: String,
    pub image: Image,
    pub png: Vec<u8>,
}

impl Shot {
    fn new(name: String, image: Image) -> Self {
        let png = encode_png(&image);
        Self { name, image, png }
    }
}

#[derive(Default)]
pub struct Album {
    shots: Vec<Shot>,
    sheet: Option<Shot>,
}

impl Album {
    pub fn render(moments: Vec<Moment>, listed: bool, format: SketchPaste) -> Self {
        if moments.is_empty() {
            return Self::default();
        }
        let renderer = Renderer::new(std::fs::read(r"C:\Windows\Fonts\segoeuib.ttf").ok());
        let mut frames = Vec::with_capacity(moments.len());
        let mut crops = Vec::with_capacity(moments.len());
        for (i, m) in moments.into_iter().enumerate() {
            let badge = listed.then(|| format!("#{}  {}", i + 1, clock(m.sample as f64 / SAMPLE_RATE as f64)));
            let frame = renderer.render(&m, badge.as_deref());
            let crop = if format == SketchPaste::Zooms && !m.strokes.is_empty() {
                let ink: Vec<_> = m.strokes.iter().flat_map(|s| s.points.iter().copied()).collect();
                renderer.crop(&frame, &ink, m.image.width)
            } else {
                None
            };
            frames.push(frame);
            crops.push(crop);
        }
        // A single frame is already the sheet. Use its encoded bytes twice.
        let sheet = if frames.len() > 1 {
            renderer.contact_sheet(&frames).map(|image| Shot::new("sheet.png".into(), image))
        } else {
            None
        };
        let mut shots = Vec::new();
        for (index, (frame, crop)) in frames.into_iter().zip(crops).enumerate() {
            let n = index + 1;
            shots.push(Shot::new(format!("frame-{n}.png"), frame));
            if let Some(crop) = crop {
                shots.push(Shot::new(format!("frame-{n}-zoom.png"), crop));
            }
        }
        Self { shots, sheet }
    }

    pub fn attachments(&self, format: SketchPaste) -> &[Shot] {
        if format == SketchPaste::Overview {
            if let Some(sheet) = &self.sheet {
                return std::slice::from_ref(sheet);
            }
        }
        &self.shots
    }

    pub fn save(&self) -> Option<PathBuf> {
        let first = self.shots.first()?;
        let root = crate::paths::sketches_dir();
        let folder = root.join(format!("sketch-{}", chrono::Local::now().format("%Y%m%d-%H%M%S-%3f")));
        std::fs::create_dir_all(&folder).ok()?;
        for shot in &self.shots {
            std::fs::write(folder.join(&shot.name), &shot.png).ok()?;
        }
        if let Some(sheet) = &self.sheet {
            std::fs::write(folder.join(&sheet.name), &sheet.png).ok()?;
        } else if !self.shots.iter().skip(1).any(|s| !s.name.ends_with("-zoom.png")) {
            std::fs::write(folder.join("sheet.png"), &first.png).ok()?;
        }
        Some(folder)
    }
}

fn sketch_folder(name: &str) -> bool {
    let Some(stamp) = name.strip_prefix("sketch-") else { return false };
    chrono::NaiveDateTime::parse_from_str(stamp, "%Y%m%d-%H%M%S").is_ok()
        || chrono::NaiveDateTime::parse_from_str(stamp, "%Y%m%d-%H%M%S-%3f").is_ok()
}

pub fn purge(retention: SketchRetention) {
    let Ok(entries) = std::fs::read_dir(crate::paths::sketches_dir()) else { return };
    let cutoff = SystemTime::now() - keep(retention);
    for entry in entries.flatten() {
        let old = entry.metadata().and_then(|m| m.modified()).is_ok_and(|t| t < cutoff);
        if old && entry.file_type().is_ok_and(|t| t.is_dir()) && sketch_folder(&entry.file_name().to_string_lossy()) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quill_core::sketch::{MomentKind, Place, Point, Stroke};
    use std::sync::Arc;

    #[test]
    fn sketch_retention_and_folder_names() {
        assert_eq!(keep(SketchRetention::Hour).as_secs(), 3600);
        assert_eq!(keep(SketchRetention::default()).as_secs(), 86400);
        assert_eq!(keep(SketchRetention::Week).as_secs(), 604800);
        assert!(sketch_folder("sketch-20261227-142938"));
        assert!(sketch_folder("sketch-20261227-142938-001"));
        assert!(!sketch_folder("sketch-backup"));
    }

    fn marked() -> Moment {
        Moment {
            kind: MomentKind::Marks, sample: SAMPLE_RATE, click: None, place: Place::default(),
            image: Arc::new(Image { width: 1280, height: 720, rgba: vec![255; 1280 * 720 * 4] }),
            strokes: vec![Stroke { start_sample: 0, points: vec![Point { x: 80., y: 100. }, Point { x: 300., y: 150. }] }],
        }
    }

    #[test]
    fn sketch_formats_preserve_files_and_attachment_order() {
        for format in [SketchPaste::Overview, SketchPaste::Frames, SketchPaste::Zooms] {
            let album = Album::render(vec![marked(), marked()], true, format);
            let names: Vec<_> = album.attachments(format).iter().map(|s| s.name.as_str()).collect();
            assert!(album.sheet.is_some());
            assert_eq!(album.shots.iter().filter(|s| !s.name.contains("zoom")).count(), 2);
            match format {
                SketchPaste::Overview => assert_eq!(names, ["sheet.png"]),
                SketchPaste::Frames => assert_eq!(names, ["frame-1.png", "frame-2.png"]),
                SketchPaste::Zooms => assert_eq!(names, ["frame-1.png", "frame-1-zoom.png", "frame-2.png", "frame-2-zoom.png"]),
            }
        }
        let one = Album::render(vec![marked()], true, SketchPaste::Overview);
        assert_eq!(one.attachments(SketchPaste::Overview)[0].name, "frame-1.png");
        assert!(one.sheet.is_none());
        assert!(Album::render(vec![], false, SketchPaste::Frames).shots.is_empty());
    }
}
