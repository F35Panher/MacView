use std::{
    error::Error,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use eframe::egui::epaint::Vertex;
use eframe::egui::{
    self, Color32, ColorImage, Key, Mesh, Pos2, Rect, Sense, Shape, TextureHandle, TextureOptions,
    Vec2,
};

use crate::loader::{DecodedImage, Loader, index_directory, index_folder};
#[cfg(target_os = "macos")]
use crate::native_menu::NativeMenu;

pub struct ViewerApp {
    loader: Loader,
    files: Vec<PathBuf>,
    index: Option<usize>,
    texture: Option<TextureHandle>,
    texture_path: Option<PathBuf>,
    zoom: f32,
    pan: Vec2,
    fit_to_window: bool,
    quarter_turns: u8,
    flip_x: bool,
    flip_y: bool,
    show_hud: bool,
    show_folder_list: bool,
    fullscreen: bool,
    path_entry: String,
    status: Option<String>,
    #[cfg(target_os = "macos")]
    native_menu: NativeMenu,
}

#[derive(Default)]
struct Shortcuts {
    open: bool,
    next: bool,
    previous: bool,
    rotate_cw: bool,
    rotate_ccw: bool,
    flip_x: bool,
    flip_y: bool,
    delete: bool,
    hud: bool,
    fit: bool,
    actual_size: bool,
    zoom_in: bool,
    zoom_out: bool,
    fullscreen: bool,
    escape: bool,
    focus_path: bool,
}

impl ViewerApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        initial_path: Option<PathBuf>,
    ) -> Result<Self, Box<dyn Error + Send + Sync>> {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        #[cfg(target_os = "macos")]
        let native_menu =
            NativeMenu::install(cc.egui_ctx.clone()).map_err(std::io::Error::other)?;
        let mut app = Self {
            loader: Loader::new()?,
            files: Vec::new(),
            index: None,
            texture: None,
            texture_path: None,
            zoom: 1.0,
            pan: Vec2::ZERO,
            fit_to_window: true,
            quarter_turns: 0,
            flip_x: false,
            flip_y: false,
            show_hud: false,
            show_folder_list: true,
            fullscreen: false,
            path_entry: String::new(),
            status: None,
            #[cfg(target_os = "macos")]
            native_menu,
        };
        if let Some(path) = initial_path {
            app.open_path(path);
        }
        Ok(app)
    }

    fn current_path(&self) -> Option<&Path> {
        self.files.get(self.index?).map(PathBuf::as_path)
    }

    fn open_path(&mut self, path: PathBuf) {
        if path.is_dir() {
            self.open_folder(path);
            return;
        }
        match index_directory(&path) {
            Ok(files) => {
                let selected_name = path.file_name();
                let Some(index) = files
                    .iter()
                    .position(|candidate| candidate.file_name() == selected_name)
                else {
                    self.status = Some(format!(
                        "Could not find {} in its parent folder",
                        path.display()
                    ));
                    return;
                };
                self.files = files;
                self.index = Some(index);
                self.path_entry = path.display().to_string();
                self.reset_image_view();
                self.status = None;
            }
            Err(error) => {
                self.status = Some(format!("Could not index folder: {error}"));
            }
        }
    }

    fn open_dialog(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter(
                "Images",
                &[
                    "jpg", "jpeg", "png", "webp", "heic", "heif", "tif", "tiff", "bmp", "psd",
                ],
            )
            .pick_file()
        {
            self.open_path(path);
        }
    }

    fn open_folder_dialog(&mut self) {
        if let Some(path) = rfd::FileDialog::new().pick_folder() {
            self.open_folder(path);
        }
    }

    fn open_folder(&mut self, path: PathBuf) {
        match index_folder(&path) {
            Ok(files) if files.is_empty() => {
                self.files.clear();
                self.index = None;
                self.path_entry = path.display().to_string();
                self.reset_image_view();
                self.status = Some(format!("No supported images in {}", path.display()));
            }
            Ok(files) => {
                self.files = files;
                self.index = Some(0);
                self.path_entry = self.files[0].display().to_string();
                self.reset_image_view();
                self.status = None;
            }
            Err(error) => {
                self.status = Some(format!("Could not open folder: {error}"));
            }
        }
    }

    fn open_path_entry(&mut self) {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let path = match resolve_path_entry(&self.path_entry, home.as_deref()) {
            Ok(path) => path,
            Err(error) => {
                self.status = Some(error.to_owned());
                return;
            }
        };
        if path.is_dir() {
            self.open_folder(path);
        } else if path.is_file() {
            self.open_path(path);
        } else {
            self.status = Some(format!("Path does not exist: {}", path.display()));
        }
    }

    fn reset_image_view(&mut self) {
        self.texture = None;
        self.texture_path = None;
        self.pan = Vec2::ZERO;
        self.zoom = 1.0;
        self.fit_to_window = true;
        self.quarter_turns = 0;
        self.flip_x = false;
        self.flip_y = false;
    }

    fn move_by(&mut self, delta: isize) {
        let Some(next) = self
            .index
            .and_then(|current| index_after_move(current, self.files.len(), delta))
        else {
            return;
        };
        self.index = Some(next);
        self.path_entry = self.files[next].display().to_string();
        self.reset_image_view();
        self.status = None;
    }

    fn delete_current(&mut self) {
        let Some(path) = self.current_path().map(Path::to_path_buf) else {
            return;
        };
        match trash::delete(&path) {
            Ok(()) => {
                let old_index = self.index.unwrap_or(0);
                self.files.remove(old_index);
                self.index = index_after_delete(old_index, self.files.len());
                if let Some(index) = self.index {
                    self.path_entry = self.files[index].display().to_string();
                } else {
                    self.path_entry.clear();
                }
                self.reset_image_view();
                self.status = Some(format!("Moved {} to Trash", path.display()));
            }
            Err(error) => {
                self.status = Some(format!("Could not move image to Trash: {error}"));
            }
        }
    }

    fn read_shortcuts(ctx: &egui::Context) -> Shortcuts {
        let path_is_focused = ctx.memory(|memory| memory.has_focus(path_entry_id()));
        ctx.input(|input| {
            let pressed = |key| input.key_pressed(key);
            let command = input.modifiers.mac_cmd;
            Shortcuts {
                open: command && pressed(Key::O),
                next: !path_is_focused && (pressed(Key::ArrowRight) || pressed(Key::Space)),
                previous: !path_is_focused && pressed(Key::ArrowLeft),
                rotate_cw: !path_is_focused && pressed(Key::R),
                rotate_ccw: !path_is_focused && !command && pressed(Key::L),
                flip_x: !path_is_focused && pressed(Key::H),
                flip_y: !path_is_focused && pressed(Key::V),
                delete: !path_is_focused && (pressed(Key::Delete) || pressed(Key::Backspace)),
                hud: !path_is_focused && pressed(Key::I),
                fit: !path_is_focused && pressed(Key::F),
                actual_size: !path_is_focused && pressed(Key::Num1),
                zoom_in: !path_is_focused && (pressed(Key::Plus) || pressed(Key::Equals)),
                zoom_out: !path_is_focused && pressed(Key::Minus),
                fullscreen: !path_is_focused
                    && (pressed(Key::Enter)
                        || (command && input.modifiers.ctrl && pressed(Key::F))),
                escape: pressed(Key::Escape),
                focus_path: command && pressed(Key::L),
            }
        })
    }

    fn apply_shortcuts(&mut self, ctx: &egui::Context) {
        let keys = Self::read_shortcuts(ctx);
        if keys.open {
            self.open_dialog();
        }
        if keys.focus_path {
            ctx.memory_mut(|memory| memory.request_focus(path_entry_id()));
        }
        if keys.delete {
            self.delete_current();
        } else if keys.next {
            self.move_by(1);
        } else if keys.previous {
            self.move_by(-1);
        }
        if keys.rotate_cw {
            self.quarter_turns = (self.quarter_turns + 1) % 4;
        }
        if keys.rotate_ccw {
            self.quarter_turns = (self.quarter_turns + 3) % 4;
        }
        if keys.flip_x {
            self.flip_x = !self.flip_x;
        }
        if keys.flip_y {
            self.flip_y = !self.flip_y;
        }
        if keys.hud {
            self.show_hud = !self.show_hud;
        }
        if keys.fit {
            self.fit_to_window = true;
            self.pan = Vec2::ZERO;
        }
        if keys.actual_size {
            self.zoom = 1.0;
            self.fit_to_window = false;
            self.pan = Vec2::ZERO;
        }
        if keys.zoom_in {
            self.zoom_at_center(1.2, ctx);
        }
        if keys.zoom_out {
            self.zoom_at_center(1.0 / 1.2, ctx);
        }
        if keys.fullscreen {
            self.fullscreen = !self.fullscreen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
        }
        if keys.escape {
            if self.show_hud {
                self.show_hud = false;
            } else if self.fullscreen {
                self.fullscreen = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            }
        }
    }

    fn zoom_at_center(&mut self, factor: f32, ctx: &egui::Context) {
        let center = ctx.content_rect().center();
        self.zoom_at_pointer(factor, center, center);
    }
}

impl eframe::App for ViewerApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.apply_shortcuts(&ctx);

        #[cfg(target_os = "macos")]
        {
            let commands = self.native_menu.drain_events().collect::<Vec<_>>();
            for command in commands {
                match command.as_str() {
                    "open-image" => self.open_dialog(),
                    "open-folder" => self.open_folder_dialog(),
                    "focus-path" => {
                        ctx.memory_mut(|memory| memory.request_focus(path_entry_id()));
                    }
                    "delete" => self.delete_current(),
                    command if is_exit_menu_command(command) => {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    "about" | "help" => {
                        self.status = Some("MacView — native Rust image viewer".to_owned());
                    }
                    "rotate-left" => self.quarter_turns = (self.quarter_turns + 3) % 4,
                    "rotate-right" => self.quarter_turns = (self.quarter_turns + 1) % 4,
                    "flip-horizontal" => self.flip_x = !self.flip_x,
                    "flip-vertical" => self.flip_y = !self.flip_y,
                    "toggle-folder" => self.show_folder_list = !self.show_folder_list,
                    "toggle-info" => self.show_hud = !self.show_hud,
                    "fit" => {
                        self.fit_to_window = true;
                        self.pan = Vec2::ZERO;
                    }
                    "actual-size" => {
                        self.zoom = 1.0;
                        self.fit_to_window = false;
                        self.pan = Vec2::ZERO;
                    }
                    "fullscreen" => {
                        self.fullscreen = !self.fullscreen;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
                    }
                    _ => {}
                }
            }
        }

        if let Some(path) = ctx.input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .next()
        }) {
            self.open_path(path);
        }

        if let Some(index) = self.index {
            self.loader.request_window(&self.files, index);
        }
        let decode_errors = self.loader.poll();
        if let Some(error) = decode_errors.into_iter().next() {
            self.status = Some(format!("Could not decode image: {error}"));
        }

        egui::Panel::top("viewer_toolbar").show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button("File", |ui| {
                    if ui.button("Open Image…     ⌘O").clicked() {
                        self.open_dialog();
                        ui.close();
                    }
                    if ui.button("Open Folder…").clicked() {
                        self.open_folder_dialog();
                        ui.close();
                    }
                    if ui.button("Open Path…     ⌘L").clicked() {
                        ctx.memory_mut(|memory| memory.request_focus(path_entry_id()));
                        ui.close();
                    }
                    ui.separator();
                    if ui
                        .add_enabled(self.index.is_some(), egui::Button::new("🗑 Move to Trash"))
                        .clicked()
                    {
                        self.delete_current();
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Exit MacView     ⌘Q").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        ui.close();
                    }
                });
                ui.menu_button("Edit", |ui| {
                    if ui.button("Rotate Left     L").clicked() {
                        self.quarter_turns = (self.quarter_turns + 3) % 4;
                        ui.close();
                    }
                    if ui.button("Rotate Right    R").clicked() {
                        self.quarter_turns = (self.quarter_turns + 1) % 4;
                        ui.close();
                    }
                    if ui.button("Flip Horizontal H").clicked() {
                        self.flip_x = !self.flip_x;
                        ui.close();
                    }
                    if ui.button("Flip Vertical   V").clicked() {
                        self.flip_y = !self.flip_y;
                        ui.close();
                    }
                });
                ui.menu_button("View", |ui| {
                    if ui
                        .button(if self.show_folder_list {
                            "Hide Folder List"
                        } else {
                            "Show Folder List"
                        })
                        .clicked()
                    {
                        self.show_folder_list = !self.show_folder_list;
                        ui.close();
                    }
                    if ui
                        .button(if self.show_hud {
                            "Hide Photo Info"
                        } else {
                            "Show Photo Info"
                        })
                        .clicked()
                    {
                        self.show_hud = !self.show_hud;
                        ui.close();
                    }
                    if ui.button("Fit to Window     F").clicked() {
                        self.fit_to_window = true;
                        self.pan = Vec2::ZERO;
                        ui.close();
                    }
                    if ui.button("Actual Size       1").clicked() {
                        self.zoom = 1.0;
                        self.fit_to_window = false;
                        self.pan = Vec2::ZERO;
                        ui.close();
                    }
                    if ui.button("Toggle Fullscreen").clicked() {
                        self.fullscreen = !self.fullscreen;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
                        ui.close();
                    }
                });
                ui.menu_button("Help", |ui| {
                    ui.label("MacView — native Rust image viewer");
                });
            });
            ui.separator();

            ui.horizontal_wrapped(|ui| {
                if ui
                    .button("Open…")
                    .on_hover_text("Open image (⌘O)")
                    .clicked()
                {
                    self.open_dialog();
                }
                if ui
                    .add_enabled(
                        self.index.is_some_and(|index| index > 0),
                        egui::Button::new("← Previous"),
                    )
                    .clicked()
                {
                    self.move_by(-1);
                }
                if ui
                    .add_enabled(
                        self.index.is_some_and(|index| index + 1 < self.files.len()),
                        egui::Button::new("Next →"),
                    )
                    .clicked()
                {
                    self.move_by(1);
                }
                ui.separator();
                if ui
                    .add_enabled(self.index.is_some(), egui::Button::new("⟲ Rotate Left"))
                    .on_hover_text("Rotate counter-clockwise (L)")
                    .clicked()
                {
                    self.quarter_turns = (self.quarter_turns + 3) % 4;
                }
                if ui
                    .add_enabled(self.index.is_some(), egui::Button::new("Rotate Right ⟳"))
                    .on_hover_text("Rotate clockwise (R)")
                    .clicked()
                {
                    self.quarter_turns = (self.quarter_turns + 1) % 4;
                }
                if ui
                    .add_enabled(
                        self.index.is_some(),
                        egui::Button::new("🗑 Delete to Trash").fill(Color32::from_rgb(112, 37, 37)),
                    )
                    .on_hover_text("Move this photo to macOS Trash (Delete)")
                    .clicked()
                {
                    self.delete_current();
                }
                ui.separator();
                if ui
                    .button(if self.show_folder_list {
                        "Hide folder"
                    } else {
                        "Show folder"
                    })
                    .clicked()
                {
                    self.show_folder_list = !self.show_folder_list;
                }
                if ui
                    .button(if self.show_hud {
                        "Hide info"
                    } else {
                        "Show info"
                    })
                    .on_hover_text("Toggle photo details (I)")
                    .clicked()
                {
                    self.show_hud = !self.show_hud;
                }
                if let Some(index) = self.index {
                    ui.separator();
                    ui.label(format!("{} / {}", index + 1, self.files.len()));
                }
            });
            ui.horizontal(|ui| {
                ui.label("Path:");
                let path_id = path_entry_id();
                let field_width = (ui.available_width() - 194.0).max(120.0);
                let response = ui.add_sized(
                    [field_width, ui.spacing().interact_size.y],
                    egui::TextEdit::singleline(&mut self.path_entry)
                        .id(path_id)
                        .hint_text("Enter an image file or folder path"),
                );
                let open_path = ui.button("Open Path");
                if open_path.clicked()
                    || (response.has_focus() && ctx.input(|input| input.key_pressed(Key::Enter)))
                {
                    self.open_path_entry();
                }
                if ui.button("Open Folder…").clicked() {
                    self.open_folder_dialog();
                }
            });
        });

        if self.show_folder_list {
            egui::Panel::left("folder_images")
                .resizable(true)
                .default_size(220.0)
                .show(ui, |ui| {
                    ui.heading("Folder");
                    ui.label(format!("{} images", self.files.len()));
                    ui.separator();
                    let mut selected = None;
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        for (index, path) in self.files.iter().enumerate() {
                            let name = path
                                .file_name()
                                .and_then(|name| name.to_str())
                                .unwrap_or("(unnamed image)");
                            if ui
                                .selectable_label(self.index == Some(index), name)
                                .on_hover_text(path.display().to_string())
                                .clicked()
                            {
                                selected = Some(index);
                            }
                        }
                    });
                    if let Some(index) = selected
                        && self.index != Some(index)
                    {
                        self.index = Some(index);
                        self.path_entry = self.files[index].display().to_string();
                        self.reset_image_view();
                        self.status = None;
                    }
                });
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(Color32::BLACK))
            .show(ui, |ui| {
                let viewport = ui.available_rect_before_wrap();
                let response = ui.allocate_rect(viewport, Sense::click_and_drag());
                if response.dragged() {
                    self.pan += response.drag_delta();
                }
                self.handle_zoom_input(&ctx, viewport);

                if let Some(path) = self.current_path().map(Path::to_path_buf) {
                    if let Some(image) = self.loader.get(&path) {
                        self.ensure_texture(&ctx, &path, &image);
                        self.draw_image(ui, &ctx, viewport, &image);
                        if self.show_hud {
                            self.draw_hud(ui, viewport, &path, &image);
                        }
                    } else if self.loader.has_failed(&path) {
                        self.draw_centered_message(ui, viewport, "Could not decode image");
                    } else {
                        self.draw_centered_message(ui, viewport, "Loading image…");
                        ctx.request_repaint_after(Duration::from_millis(16));
                    }
                } else {
                    self.draw_centered_message(
                        ui,
                        viewport,
                        "Drop an image here or press ⌘O to open one",
                    );
                }

                if let Some(status) = &self.status {
                    let rect = Rect::from_min_size(
                        viewport.left_bottom() + egui::vec2(12.0, -34.0),
                        egui::vec2((viewport.width() - 24.0).max(120.0), 24.0),
                    );
                    ui.painter().text(
                        rect.left_center(),
                        egui::Align2::LEFT_CENTER,
                        status,
                        egui::FontId::proportional(13.0),
                        Color32::from_rgb(240, 190, 120),
                    );
                }
            });
    }
}

impl ViewerApp {
    fn ensure_texture(&mut self, ctx: &egui::Context, path: &Path, image: &DecodedImage) {
        if self.texture_path.as_deref() == Some(path) && self.texture.is_some() {
            return;
        }
        let color_image =
            ColorImage::from_rgba_unmultiplied([image.width, image.height], &image.rgba);
        self.texture = Some(
            ctx.load_texture(
                path.file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("image"),
                color_image,
                TextureOptions::LINEAR,
            ),
        );
        self.texture_path = Some(path.to_path_buf());
    }

    fn draw_image(
        &mut self,
        ui: &egui::Ui,
        ctx: &egui::Context,
        viewport: Rect,
        image: &Arc<DecodedImage>,
    ) {
        let Some(texture) = self.texture.as_ref() else {
            return;
        };
        let ppp = ctx.pixels_per_point().max(0.1);
        let (width, height) = oriented_dimensions(image.width, image.height, self.quarter_turns);
        if self.fit_to_window {
            self.zoom = fit_zoom(viewport.size(), width, height, ppp);
        }

        let size = Vec2::new(
            width as f32 * self.zoom / ppp,
            height as f32 * self.zoom / ppp,
        );
        let center = viewport.center() + self.pan;
        let mut mesh = Mesh::with_texture(texture.id());
        let source_corners = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
        for (u, v) in source_corners {
            let source_u = u;
            let source_v = v;
            let u = if self.flip_x { 1.0 - u } else { u };
            let v = if self.flip_y { 1.0 - v } else { v };
            let (out_u, out_v) = match self.quarter_turns {
                1 => (1.0 - v, u),
                2 => (1.0 - u, 1.0 - v),
                3 => (v, 1.0 - u),
                _ => (u, v),
            };
            let transformed_point =
                center + Vec2::new((out_u - 0.5) * size.x, (out_v - 0.5) * size.y);
            mesh.vertices.push(Vertex {
                pos: transformed_point,
                uv: Pos2::new(source_u, source_v),
                color: Color32::WHITE,
            });
        }
        mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
        ui.painter().add(Shape::mesh(mesh));
    }

    fn handle_zoom_input(&mut self, ctx: &egui::Context, viewport: Rect) {
        let (scroll_y, pinch_zoom, pointer) = ctx.input(|input| {
            (
                input.smooth_scroll_delta.y,
                input.zoom_delta(),
                input.pointer.hover_pos(),
            )
        });
        if let Some(pointer) = pointer.filter(|pointer| viewport.contains(*pointer)) {
            if scroll_y.abs() > 0.0 {
                self.zoom_at_pointer(1.12_f32.powf(scroll_y / 100.0), pointer, viewport.center());
            }
            if (pinch_zoom - 1.0).abs() > f32::EPSILON {
                self.zoom_at_pointer(pinch_zoom, pointer, viewport.center());
            }
        }
    }

    fn zoom_at_pointer(&mut self, factor: f32, pointer: Pos2, viewport_center: Pos2) {
        let old_zoom = self.zoom.max(0.0001);
        let new_zoom = (old_zoom * factor).clamp(0.01, 128.0);
        let cursor_from_center = pointer - viewport_center;
        self.pan = zoom_pan(self.pan, cursor_from_center, old_zoom, new_zoom);
        self.zoom = new_zoom;
        self.fit_to_window = false;
    }

    fn draw_hud(&self, ui: &egui::Ui, viewport: Rect, path: &Path, image: &DecodedImage) {
        let (width, height) = oriented_dimensions(image.width, image.height, self.quarter_turns);
        let mut lines = vec![
            path.file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("Image")
                .to_owned(),
            format!(
                "{width} × {height}   {}   {:.0}%",
                format_file_size(image.file_size),
                self.zoom * 100.0
            ),
        ];
        if let Some(camera) = &image.exif.camera {
            lines.push(format!("Camera: {camera}"));
        }
        if let Some(focal) = &image.exif.focal_length {
            lines.push(format!("Focal length: {focal}"));
        }
        if let Some(iso) = &image.exif.iso {
            lines.push(format!("ISO: {iso}"));
        }
        if let Some(shutter) = &image.exif.shutter_speed {
            lines.push(format!("Shutter: {shutter}"));
        }

        let text = lines.join("\n");
        let galley =
            ui.painter()
                .layout_no_wrap(text, egui::FontId::proportional(14.0), Color32::WHITE);
        let rect = Rect::from_min_size(
            viewport.left_top() + egui::vec2(14.0, 14.0),
            galley.size() + egui::vec2(24.0, 20.0),
        );
        ui.painter()
            .rect_filled(rect, 8.0, Color32::from_rgba_unmultiplied(12, 12, 12, 210));
        ui.painter()
            .galley(rect.min + egui::vec2(12.0, 10.0), galley, Color32::WHITE);
    }

    fn draw_centered_message(&self, ui: &egui::Ui, viewport: Rect, text: &str) {
        ui.painter().text(
            viewport.center(),
            egui::Align2::CENTER_CENTER,
            text,
            egui::FontId::proportional(18.0),
            Color32::from_gray(175),
        );
    }
}

fn oriented_dimensions(width: usize, height: usize, quarter_turns: u8) -> (usize, usize) {
    if quarter_turns.is_multiple_of(2) {
        (width, height)
    } else {
        (height, width)
    }
}

fn path_entry_id() -> egui::Id {
    egui::Id::unique("macview_path_entry")
}

fn resolve_path_entry(input: &str, home: Option<&Path>) -> Result<PathBuf, &'static str> {
    let input = input.trim();
    if input.is_empty() {
        return Err("Enter an image file or folder path");
    }
    if input == "~" {
        return home
            .map(Path::to_path_buf)
            .ok_or("Could not resolve the home directory");
    }
    if let Some(relative) = input.strip_prefix("~/") {
        return home
            .map(|home| home.join(relative))
            .ok_or("Could not resolve the home directory");
    }
    Ok(PathBuf::from(input))
}

fn index_after_move(current: usize, file_count: usize, delta: isize) -> Option<usize> {
    let next = current.checked_add_signed(delta)?;
    (current < file_count && next < file_count).then_some(next)
}

fn index_after_delete(deleted_index: usize, remaining_count: usize) -> Option<usize> {
    if remaining_count == 0 {
        None
    } else {
        Some(deleted_index.min(remaining_count - 1))
    }
}

fn is_exit_menu_command(command: &str) -> bool {
    matches!(command, "quit" | "exit")
}

fn fit_zoom(viewport: Vec2, image_width: usize, image_height: usize, ppp: f32) -> f32 {
    if image_width == 0 || image_height == 0 {
        return 1.0;
    }
    (viewport.x * ppp / image_width as f32)
        .min(viewport.y * ppp / image_height as f32)
        .clamp(0.0001, 128.0)
}

fn zoom_pan(pan: Vec2, cursor_from_center: Vec2, old_zoom: f32, new_zoom: f32) -> Vec2 {
    let ratio = new_zoom / old_zoom.max(0.0001);
    cursor_from_center - (cursor_from_center - pan) * ratio
}

fn format_file_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ViewerApp, fit_zoom, index_after_delete, index_after_move, is_exit_menu_command,
        oriented_dimensions, path_entry_id, resolve_path_entry, zoom_pan,
    };
    use eframe::egui::{self, Event, Key, Modifiers, RawInput, Vec2};
    use std::path::Path;

    fn shortcuts_for_key(key: Key, path_focused: bool) -> super::Shortcuts {
        let ctx = egui::Context::default();
        if path_focused {
            ctx.memory_mut(|memory| memory.request_focus(path_entry_id()));
        }
        let mut shortcuts = super::Shortcuts::default();
        let mut input = RawInput::default();
        input.events.push(Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        let mut output = ctx.run_ui(input, |ui| {
            shortcuts = ViewerApp::read_shortcuts(ui.ctx());
        });
        output.textures_delta.clear();
        shortcuts
    }

    #[test]
    fn zoom_keeps_the_image_point_under_the_cursor_fixed() {
        let pan = Vec2::new(12.0, -8.0);
        let cursor = Vec2::new(120.0, 64.0);
        let old_zoom = 2.0;
        let new_zoom = 3.5;
        let new_pan = zoom_pan(pan, cursor, old_zoom, new_zoom);

        let before = (cursor - pan) / old_zoom;
        let after = (cursor - new_pan) / new_zoom;
        assert!((before.x - after.x).abs() < 0.0001);
        assert!((before.y - after.y).abs() < 0.0001);
    }

    #[test]
    fn fit_uses_physical_pixels_for_retina_displays() {
        assert_eq!(fit_zoom(Vec2::new(500.0, 300.0), 1000, 600, 2.0), 1.0);
    }

    #[test]
    fn quarter_turns_swap_display_dimensions() {
        assert_eq!(oriented_dimensions(640, 480, 1), (480, 640));
        assert_eq!(oriented_dimensions(640, 480, 2), (640, 480));
    }

    #[test]
    fn path_input_supports_whitespace_and_home_expansion() {
        let home = Path::new("/Users/viewer");
        assert_eq!(
            resolve_path_entry(" ~/Pictures ", Some(home)).unwrap(),
            home.join("Pictures")
        );
        assert_eq!(
            resolve_path_entry("/tmp/photo.jpg", Some(home)).unwrap(),
            Path::new("/tmp/photo.jpg")
        );
        assert!(resolve_path_entry("  ", Some(home)).is_err());
        assert!(resolve_path_entry("~/Pictures", None).is_err());
    }

    #[test]
    fn previous_and_delete_shortcuts_are_distinct_and_path_safe() {
        let backspace = shortcuts_for_key(Key::Backspace, false);
        assert!(backspace.delete);
        assert!(!backspace.previous);

        let delete = shortcuts_for_key(Key::Delete, false);
        assert!(delete.delete);

        let left = shortcuts_for_key(Key::ArrowLeft, false);
        assert!(left.previous);
        assert!(!left.delete);

        let editing_path = shortcuts_for_key(Key::Backspace, true);
        assert!(!editing_path.delete);
        assert!(!editing_path.previous);
    }

    #[test]
    fn folder_navigation_and_delete_choose_valid_neighbor_indices() {
        assert_eq!(index_after_move(1, 3, 1), Some(2));
        assert_eq!(index_after_move(0, 3, -1), None);
        assert_eq!(index_after_move(2, 3, 1), None);
        assert_eq!(index_after_delete(1, 2), Some(1));
        assert_eq!(index_after_delete(2, 2), Some(1));
        assert_eq!(index_after_delete(0, 0), None);
    }

    #[test]
    fn both_native_quit_and_file_exit_close_the_app() {
        assert!(is_exit_menu_command("quit"));
        assert!(is_exit_menu_command("exit"));
        assert!(!is_exit_menu_command("open-image"));
    }
}
