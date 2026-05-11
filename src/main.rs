use std::path::PathBuf;

use eframe::egui::{
    self, Color32, Key, Rect, RichText, Sense, Stroke, TextEdit, TextureOptions, Vec2, pos2, vec2,
};
use image::DynamicImage;

fn main() -> eframe::Result<()> {
    let path = std::env::args().nth(1).unwrap_or_else(|| {
        eprintln!("Usage: img-export <image.png>");
        std::process::exit(1);
    });
    let image = image::open(&path).unwrap_or_else(|e| {
        eprintln!("Cannot open image: {e}");
        std::process::exit(1);
    });
    eframe::run_native(
        &format!("img-export-rs — {path}"),
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default().with_inner_size([1200.0, 800.0]),
            ..Default::default()
        },
        Box::new(move |_cc| Ok(Box::new(App::new(PathBuf::from(&path), image)))),
    )
}

struct App {
    image: DynamicImage,
    source_dir: PathBuf,
    texture: Option<egui::TextureHandle>,
    scroll_offset: Vec2,
    zoom: f32,
    first_frame: bool,
    selection: Option<[i32; 2]>, // top-left in image pixels
    // None = button up; Some(true) = moving selection; Some(false) = placing new selection
    drag_mode: Option<bool>,
    drag_accum: Vec2, // sub-pixel remainder while moving
    sel_width: u32,
    sel_height: u32,
    sel_width_str: String,
    sel_height_str: String,
    filename: String,
    counter_str: String, // e.g. "01" → pad-width=2, value=1
    status_msg: String,
}

impl App {
    fn new(source_path: PathBuf, image: DynamicImage) -> Self {
        let stem = source_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("export");
        let filename = format!("{stem}_%d.png");
        let source_dir = source_path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        Self {
            image,
            source_dir,
            texture: None,
            scroll_offset: Vec2::ZERO,
            zoom: 1.0,
            first_frame: true,
            selection: None,
            drag_mode: None,
            drag_accum: Vec2::ZERO,
            sel_width: 80,
            sel_height: 80,
            sel_width_str: "80".to_string(),
            sel_height_str: "80".to_string(),
            filename,
            counter_str: "01".to_string(),
            status_msg: String::new(),
        }
    }

    fn ensure_texture(&mut self, ctx: &egui::Context) {
        if self.texture.is_some() {
            return;
        }
        let rgba = self.image.to_rgba8();
        let size = [rgba.width() as usize, rgba.height() as usize];
        let color_image = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
        self.texture = Some(ctx.load_texture("img", color_image, TextureOptions::NEAREST));
    }

    fn do_export(&mut self) {
        let Some([sx, sy]) = self.selection else {
            self.status_msg = "No selection — click the image first".into();
            return;
        };
        let iw = self.image.width() as i32;
        let ih = self.image.height() as i32;
        let sw = self.sel_width as i32;
        let sh = self.sel_height as i32;
        if sw > iw || sh > ih {
            self.status_msg = "Selection larger than image".into();
            return;
        }
        let x = sx.clamp(0, iw - sw) as u32;
        let y = sy.clamp(0, ih - sh) as u32;
        let crop = self.image.crop_imm(x, y, sw as u32, sh as u32);
        let out_path = self.source_dir.join(self.filename.replace("%d", &self.counter_str));
        match crop.save(&out_path) {
            Ok(()) => {
                self.status_msg = format!("Saved: {}", out_path.display());
                self.counter_str = next_counter(&self.counter_str);
            }
            Err(e) => self.status_msg = format!("Error: {e}"),
        }
    }

    fn draw_viewer(&mut self, ui: &mut egui::Ui) {
        let img_w = self.image.width() as f32;
        let img_h = self.image.height() as f32;

        let (response, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        let pr = response.rect;

        // Centre the image in the panel on the very first frame
        if self.first_frame {
            self.first_frame = false;
            self.scroll_offset = vec2(
                img_w / 2.0 - pr.width() / (2.0 * self.zoom),
                img_h / 2.0 - pr.height() / (2.0 * self.zoom),
            );
        }

        painter.rect_filled(pr, 0.0, Color32::from_gray(50));

        self.ensure_texture(ui.ctx());
        let tex_id = self.texture.as_ref().unwrap().id();

        let img_rect = Rect::from_min_size(
            pr.min - self.scroll_offset * self.zoom,
            vec2(img_w * self.zoom, img_h * self.zoom),
        );
        painter.image(
            tex_id,
            img_rect,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );

        if let Some([sx, sy]) = self.selection {
            let sel_screen = Rect::from_min_size(
                pr.min + (vec2(sx as f32, sy as f32) - self.scroll_offset) * self.zoom,
                vec2(self.sel_width as f32 * self.zoom, self.sel_height as f32 * self.zoom),
            );
            painter.rect(
                sel_screen,
                0.0,
                Color32::TRANSPARENT,
                Stroke::new(1.5, Color32::from_rgb(255, 200, 0)),
            );
        }

        let button_down = response.is_pointer_button_down_on();

        // Decide drag mode on the first frame the button is held
        if button_down && self.drag_mode.is_none() {
            if let Some(pos) = response.interact_pointer_pos() {
                let inside = self.selection.map_or(false, |[sx, sy]| {
                    Rect::from_min_size(
                        pr.min + (vec2(sx as f32, sy as f32) - self.scroll_offset) * self.zoom,
                        vec2(self.sel_width as f32 * self.zoom, self.sel_height as f32 * self.zoom),
                    )
                    .contains(pos)
                });
                self.drag_mode = Some(inside);
                self.drag_accum = Vec2::ZERO;
            }
        } else if !button_down {
            self.drag_mode = None;
        }

        let iw = self.image.width() as i32;
        let ih = self.image.height() as i32;
        let sw = self.sel_width as i32;
        let sh = self.sel_height as i32;

        match self.drag_mode {
            Some(true) => {
                // Move existing selection relative to the drag delta
                self.drag_accum += response.drag_delta() / self.zoom;
                let dx = self.drag_accum.x as i32;
                let dy = self.drag_accum.y as i32;
                self.drag_accum -= vec2(dx as f32, dy as f32);
                if dx != 0 || dy != 0 {
                    if let Some([x, y]) = &mut self.selection {
                        *x = (*x + dx).clamp(0, (iw - sw).max(0));
                        *y = (*y + dy).clamp(0, (ih - sh).max(0));
                    }
                }
            }
            Some(false) => {
                // Place new selection centred on cursor
                if let Some(pos) = response.interact_pointer_pos() {
                    let img_x = ((pos.x - pr.min.x) / self.zoom + self.scroll_offset.x) as i32;
                    let img_y = ((pos.y - pr.min.y) / self.zoom + self.scroll_offset.y) as i32;
                    self.selection = Some([
                        (img_x - sw / 2).clamp(0, (iw - sw).max(0)),
                        (img_y - sh / 2).clamp(0, (ih - sh).max(0)),
                    ]);
                    self.status_msg.clear();
                }
            }
            None => {}
        }

        if response.hovered() {
            let (delta, ctrl, shift, hover_pos) = ui.ctx().input(|i| {
                let mut d = Vec2::ZERO;
                let mut ctrl = false;
                let mut shift = false;
                for ev in &i.events {
                    if let egui::Event::MouseWheel { unit, delta, modifiers, .. } = ev {
                        let scale = match unit {
                            egui::MouseWheelUnit::Point => 1.0_f32,
                            egui::MouseWheelUnit::Line => 16.0,
                            egui::MouseWheelUnit::Page => 400.0,
                        };
                        d += *delta * scale;
                        ctrl = modifiers.ctrl;
                        shift = modifiers.shift;
                    }
                }
                (d, ctrl, shift, i.pointer.hover_pos())
            });

            if delta != Vec2::ZERO {
                if ctrl {
                    if let Some(cursor) = hover_pos {
                        let factor = (1.0 + delta.y * 0.005).clamp(0.2, 5.0);
                        let cx = (cursor.x - pr.min.x) / self.zoom + self.scroll_offset.x;
                        let cy = (cursor.y - pr.min.y) / self.zoom + self.scroll_offset.y;
                        self.zoom = (self.zoom * factor).clamp(0.05, 64.0);
                        self.scroll_offset.x = cx - (cursor.x - pr.min.x) / self.zoom;
                        self.scroll_offset.y = cy - (cursor.y - pr.min.y) / self.zoom;
                    }
                } else if shift {
                    self.scroll_offset.x -= delta.y / self.zoom;
                } else {
                    self.scroll_offset.y -= delta.y / self.zoom;
                    self.scroll_offset.x -= delta.x / self.zoom;
                }
            }
        }

        if self.selection.is_some() {
            let (l, r, u, d, shift) = ui.ctx().input(|i| (
                i.key_pressed(Key::ArrowLeft),
                i.key_pressed(Key::ArrowRight),
                i.key_pressed(Key::ArrowUp),
                i.key_pressed(Key::ArrowDown),
                i.modifiers.shift,
            ));
            let step = if shift { 10 } else { 1 };
            if let Some([x, y]) = &mut self.selection {
                if l { *x = (*x - step).clamp(0, (iw - sw).max(0)); }
                if r { *x = (*x + step).clamp(0, (iw - sw).max(0)); }
                if u { *y = (*y - step).clamp(0, (ih - sh).max(0)); }
                if d { *y = (*y + step).clamp(0, (ih - sh).max(0)); }
            }
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let do_export = ctx.input(|i| i.key_pressed(Key::Enter));

        egui::TopBottomPanel::bottom("controls").min_height(56.0).show(ctx, |ui| {
            ui.add_space(5.0);
            ui.horizontal(|ui| {
                ui.label("Width:");
                if ui
                    .add(TextEdit::singleline(&mut self.sel_width_str).desired_width(50.0))
                    .changed()
                {
                    if let Ok(v) = self.sel_width_str.parse::<u32>() {
                        if v > 0 {
                            self.sel_width = v;
                        }
                    }
                }
                ui.label("px  Height:");
                if ui
                    .add(TextEdit::singleline(&mut self.sel_height_str).desired_width(50.0))
                    .changed()
                {
                    if let Ok(v) = self.sel_height_str.parse::<u32>() {
                        if v > 0 {
                            self.sel_height = v;
                        }
                    }
                }
                ui.label("px");
                ui.separator();
                ui.label("Filename:");
                ui.add(TextEdit::singleline(&mut self.filename).desired_width(200.0));
                ui.label("Counter:");
                ui.add(TextEdit::singleline(&mut self.counter_str).desired_width(55.0));
                if ui.button("Export").clicked() || do_export {
                    self.do_export();
                }
            });
            if !self.status_msg.is_empty() {
                ui.label(RichText::new(&self.status_msg).color(Color32::LIGHT_GREEN));
            }
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            self.draw_viewer(ui);
        });
    }
}

fn next_counter(s: &str) -> String {
    let width = s.len().max(1);
    let value: u32 = s.parse::<u32>().unwrap_or(0).saturating_add(1);
    format!("{value:0>width$}")
}
