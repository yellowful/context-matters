use std::sync::mpsc::Sender;
use tray_icon::{
    menu::{Menu, MenuEvent, MenuItem},
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
};

const TRAY_ICON_PNG: &[u8] = include_bytes!("../../assets/icons/32x32.png");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    ToggleQuickPanel,
    ShowMainWindow,
    QuitApp,
}

pub struct TrayController {
    tray: TrayIcon,
}

impl TrayController {
    pub fn setup(tx: Sender<TrayCommand>) -> Result<Self, String> {
        let open_item = MenuItem::with_id("open", "開啟 Context Matters", true, None);
        let quit_item = MenuItem::with_id("quit", "結束應用程式", true, None);
        let menu = Menu::with_items(&[&open_item, &quit_item]).map_err(|e| e.to_string())?;

        let mut builder = TrayIconBuilder::new()
            .with_id("context-tray")
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip("Context Matters");

        if let Ok(icon) = load_tray_icon() {
            builder = builder.with_icon(icon).with_icon_as_template(true);
        }

        let tray = builder.build().map_err(|e| e.to_string())?;

        let menu_tx = tx.clone();
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| match event.id().as_ref() {
            "open" => {
                let _ = menu_tx.send(TrayCommand::ShowMainWindow);
            }
            "quit" => {
                let _ = menu_tx.send(TrayCommand::QuitApp);
            }
            _ => {}
        }));

        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let _ = tx.send(TrayCommand::ToggleQuickPanel);
            }
        }));

        Ok(Self { tray })
    }

    pub fn set_title(&self, title: Option<&str>) {
        self.tray.set_title(title);
    }
}

fn load_tray_icon() -> Result<Icon, String> {
    let img = image::load_from_memory(TRAY_ICON_PNG)
        .map_err(|e| e.to_string())?
        .into_rgba8();
    let (width, height) = img.dimensions();
    Icon::from_rgba(img.into_raw(), width, height).map_err(|e| e.to_string())
}
