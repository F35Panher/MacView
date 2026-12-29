use muda::{
    Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu,
    accelerator::{Accelerator, Code, Modifiers},
};
use std::sync::{Arc, mpsc};

pub struct NativeMenu {
    _menu: Menu,
    rx: mpsc::Receiver<MenuEvent>,
}

impl NativeMenu {
    pub fn install(ctx: eframe::egui::Context) -> Result<Self, String> {
        let about = MenuItem::with_id("about", "About MacView", true, None);
        let quit = MenuItem::with_id(
            "quit",
            "Quit MacView",
            true,
            Some(Accelerator::new(Modifiers::META, Code::KeyQ)),
        );
        let app_menu = Submenu::with_items(
            "MacView",
            true,
            &[&about, &PredefinedMenuItem::separator(), &quit],
        )
        .map_err(|error| error.to_string())?;

        let open_image = MenuItem::with_id(
            "open-image",
            "Open Image…",
            true,
            Some(Accelerator::new(Modifiers::META, Code::KeyO)),
        );
        let open_folder = MenuItem::with_id("open-folder", "Open Folder…", true, None);
        let focus_path = MenuItem::with_id("focus-path", "Open Path…", true, None);
        let delete = MenuItem::with_id("delete", "🗑 Move to Trash", true, None);
        let exit = MenuItem::with_id(
            "exit",
            "Exit MacView",
            true,
            Some(Accelerator::new(Modifiers::META, Code::KeyQ)),
        );
        let file_menu = Submenu::with_items(
            "File",
            true,
            &[
                &open_image,
                &open_folder,
                &focus_path,
                &PredefinedMenuItem::separator(),
                &delete,
                &PredefinedMenuItem::separator(),
                &exit,
            ],
        )
        .map_err(|error| error.to_string())?;

        let rotate_left = MenuItem::with_id("rotate-left", "Rotate Left", true, None);
        let rotate_right = MenuItem::with_id("rotate-right", "Rotate Right", true, None);
        let flip_horizontal = MenuItem::with_id("flip-horizontal", "Flip Horizontal", true, None);
        let flip_vertical = MenuItem::with_id("flip-vertical", "Flip Vertical", true, None);
        let edit_menu = Submenu::with_items(
            "Edit",
            true,
            &[
                &rotate_left,
                &rotate_right,
                &PredefinedMenuItem::separator(),
                &flip_horizontal,
                &flip_vertical,
            ],
        )
        .map_err(|error| error.to_string())?;

        let folder_list = MenuItem::with_id("toggle-folder", "Show/Hide Folder List", true, None);
        let info = MenuItem::with_id("toggle-info", "Show/Hide Photo Info", true, None);
        let fit = MenuItem::with_id("fit", "Fit to Window", true, None);
        let actual = MenuItem::with_id("actual-size", "Actual Size", true, None);
        let fullscreen = MenuItem::with_id("fullscreen", "Toggle Fullscreen", true, None);
        let view_menu = Submenu::with_items(
            "View",
            true,
            &[&folder_list, &info, &fit, &actual, &fullscreen],
        )
        .map_err(|error| error.to_string())?;

        let help = MenuItem::with_id("help", "MacView Help", true, None);
        let help_menu =
            Submenu::with_items("Help", true, &[&help]).map_err(|error| error.to_string())?;
        let menu = Menu::with_items(&[&app_menu, &file_menu, &edit_menu, &view_menu, &help_menu])
            .map_err(|error| error.to_string())?;
        menu.init_for_nsapp();
        let (tx, rx) = mpsc::channel();
        MenuEvent::set_event_handler(Some(Arc::new(move |event| {
            let _ = tx.send(event);
            ctx.request_repaint();
        })));
        Ok(Self { _menu: menu, rx })
    }

    pub fn drain_events(&self) -> impl Iterator<Item = String> {
        std::iter::from_fn(|| {
            self.rx
                .try_recv()
                .ok()
                .map(|event| event.id.as_ref().to_owned())
        })
    }
}
