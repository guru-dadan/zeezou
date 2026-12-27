//! The icon in the notification area, with its menu.
//!
//! Its events come from other threads, so they are put in a channel, and the window is woken to read them.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use zeezou_core::win;

use crate::i18n::{t, tf};
use crate::icon::{self, Dot};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Command {
    Open,
    StartAll,
    StopAll,
    Quit,
}

impl Command {
    /// The name that the debug hooks use for it.
    pub fn named(name: &str) -> Option<Command> {
        match name {
            "open" => Some(Command::Open),
            "start" => Some(Command::StartAll),
            "stop" => Some(Command::StopAll),
            "quit" => Some(Command::Quit),
            _ => None,
        }
    }
}

/// What the icon shows now. The icon is only changed when this changes.
#[derive(Clone, PartialEq, Eq)]
struct Shown {
    dot: Dot,
    running: usize,
    total: usize,
    starting: bool,
    indonesian: bool,
}

struct Items {
    icon: TrayIcon,
    status: MenuItem,
    open: MenuItem,
    start: MenuItem,
    stop: MenuItem,
    quit: MenuItem,
    shown: Option<Shown>,
}

pub struct Tray {
    rx: Receiver<Command>,
    /// For the debug hooks, which do what a click would do.
    #[cfg(debug_assertions)]
    tx: Sender<Command>,
    items: Option<Items>,
}

fn icon_of(dot: Dot) -> Option<Icon> {
    Icon::from_rgba(icon::render(32, dot), 32, 32).ok()
}

impl Tray {
    /// Makes the icon. It also listens for a second start of the app, which asks this one to show itself.
    /// Without an icon (the shell may refuse it) the app works as before, and `active` says so.
    pub fn new(ctx: &egui::Context, guard: &win::Guard) -> Tray {
        let (tx, rx) = channel();
        {
            let (tx, ctx) = (tx.clone(), ctx.clone());
            guard.on_second_start(move || {
                let _ = tx.send(Command::Open);
                ctx.request_repaint();
            });
        }
        let items = Self::build(ctx, &tx);
        Tray {
            rx,
            #[cfg(debug_assertions)]
            tx,
            items,
        }
    }

    fn build(ctx: &egui::Context, tx: &Sender<Command>) -> Option<Items> {
        let (open, start, stop, quit) = (
            MenuItem::with_id("open", t("Open Zeezou"), true, None),
            MenuItem::with_id("start", t("Start all"), true, None),
            MenuItem::with_id("stop", t("Stop all"), true, None),
            MenuItem::with_id("quit", t("Quit"), true, None),
        );
        let status = MenuItem::with_id("status", "Zeezou", false, None);
        let menu = Menu::new();
        menu.append_items(&[
            &status,
            &PredefinedMenuItem::separator(),
            &open,
            &start,
            &stop,
            &PredefinedMenuItem::separator(),
            &quit,
        ])
        .ok()?;
        {
            let (tx, ctx) = (tx.clone(), ctx.clone());
            MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
                if let Some(command) = Command::named(&event.id.0) {
                    let _ = tx.send(command);
                    ctx.request_repaint();
                }
            })));
        }
        {
            let (tx, ctx) = (tx.clone(), ctx.clone());
            TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
                // A click with the left button opens the window. The right button opens the menu.
                let open = matches!(
                    event,
                    TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }
                        | TrayIconEvent::DoubleClick { button: MouseButton::Left, .. }
                );
                if open {
                    let _ = tx.send(Command::Open);
                    ctx.request_repaint();
                }
            }));
        }
        let icon = TrayIconBuilder::new()
            .with_icon(icon_of(Dot::None)?)
            .with_tooltip("Zeezou")
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()
            .ok()?;
        Some(Items { icon, status, open, start, stop, quit, shown: None })
    }

    /// The icon exists, so a closed window can go there.
    pub fn active(&self) -> bool {
        self.items.is_some()
    }

    /// What was asked since the last time: by the menu, by a click, or by a second start of the app.
    pub fn commands(&self) -> Vec<Command> {
        self.rx.try_iter().collect()
    }

    /// For the debug hooks, which do what a click would do.
    #[cfg(debug_assertions)]
    pub fn send(&self, command: Command) {
        let _ = self.tx.send(command);
    }

    /// Shows the state of the services in the icon, its tooltip, and its menu.
    pub fn show(&mut self, running: usize, total: usize, starting: bool) {
        let Some(items) = &mut self.items else { return };
        let dot = if total > 0 && running == total {
            Dot::All
        } else if running > 0 {
            Dot::Some
        } else {
            Dot::None
        };
        let now = Shown {
            dot,
            running,
            total,
            starting,
            indonesian: crate::i18n::current() == crate::i18n::Lang::Indonesian,
        };
        if items.shown.as_ref() == Some(&now) {
            return;
        }
        let line = if starting {
            t("Starting...")
        } else {
            tf("{} of {} services running", &[&running.to_string(), &total.to_string()])
        };
        items.status.set_text(&line);
        items.open.set_text(t("Open Zeezou"));
        items.start.set_text(t("Start all"));
        items.stop.set_text(t("Stop all"));
        items.quit.set_text(t("Quit"));
        let _ = items.icon.set_tooltip(Some(format!("Zeezou: {line}")));
        if items.shown.as_ref().is_none_or(|before| before.dot != dot) {
            let _ = items.icon.set_icon(icon_of(dot));
        }
        items.shown = Some(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_of_the_hooks_are_the_commands_of_the_menu() {
        assert_eq!(Command::named("open"), Some(Command::Open));
        assert_eq!(Command::named("start"), Some(Command::StartAll));
        assert_eq!(Command::named("stop"), Some(Command::StopAll));
        assert_eq!(Command::named("quit"), Some(Command::Quit));
        assert_eq!(Command::named("status"), None);
        assert_eq!(Command::named(""), None);
    }
}
