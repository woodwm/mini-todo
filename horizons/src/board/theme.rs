//! Light and dark appearance. Each profile stores its own choice.
use super::*;
use gpui_kit::component::theme::{Theme, ThemeMode};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Choice {
    /// Follow the operating system, including changes while Bearing is open.
    #[default]
    System,
    Light,
    Dark,
}

impl Global for Choice {}

impl Choice {
    pub(super) const PREFERENCE: &str = "theme";
    pub(super) const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    /// The label in Settings, which is also the saved value.
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }

    pub(super) fn parse(saved: Option<&str>) -> Self {
        Self::ALL
            .into_iter()
            .find(|choice| Some(choice.name()) == saved)
            .unwrap_or_default()
    }

    pub(super) fn current(cx: &App) -> Self {
        cx.try_global().copied().unwrap_or_default()
    }

    fn is_dark(self, system: WindowAppearance) -> bool {
        match self {
            Self::System => matches!(
                system,
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
            Self::Light => false,
            Self::Dark => true,
        }
    }

    /// Makes this the choice for every window. The board observes it to update the rest.
    pub(super) fn apply(self, cx: &mut App) {
        // Only macOS has an override for the title bar and native menus.
        cx.set_window_appearance(match self {
            Self::System => None,
            Self::Light => Some(WindowAppearance::Light),
            Self::Dark => Some(WindowAppearance::Dark),
        });
        cx.set_global(self);
    }
}

pub(super) fn is_dark(window: &Window, cx: &App) -> bool {
    let choice = Choice::current(cx);
    // Fixed-clock captures do not depend on the computer that makes them.
    #[cfg(all(target_os = "macos", feature = "preview"))]
    if launch::CLOCK.get().is_some() {
        return choice == Choice::Dark;
    }
    choice.is_dark(window.appearance())
}

/// Gives text fields and scroll bars, which the component library colours, the same theme.
pub(super) fn sync_components(window: &mut Window, cx: &mut App) {
    let dark = is_dark(window, cx);
    if Theme::global(cx).is_dark() != dark {
        let mode = if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        Theme::change(mode, Some(window), cx);
    }
    Theme::update(cx, |theme| {
        theme.colors.caret = Palette::new(dark).accent.into();
    });
}

impl Board {
    pub(super) fn observe_theme(window: &mut Window, cx: &mut Context<Self>) {
        cx.observe_global_in::<Choice>(window, Self::theme_changed)
            .detach();
        cx.observe_window_appearance(window, Self::theme_changed)
            .detach();
    }

    fn theme_changed(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        sync_components(w, cx);
        self.recolor_notes(w, cx);
        // Quick Capture and reminder cards have windows of their own.
        cx.refresh_windows();
    }
}

#[cfg(test)]
#[core::prelude::v1::test]
fn saved_choices_round_trip_and_unknown_values_follow_the_system() {
    for choice in Choice::ALL {
        assert_eq!(Choice::parse(Some(choice.name())), choice);
    }
    assert_eq!(Choice::parse(None), Choice::System);
    assert_eq!(Choice::parse(Some("Sepia")), Choice::System);
}

#[cfg(test)]
#[core::prelude::v1::test]
fn only_the_system_choice_follows_the_operating_system() {
    for (system, dark) in [
        (WindowAppearance::Light, false),
        (WindowAppearance::VibrantLight, false),
        (WindowAppearance::Dark, true),
        (WindowAppearance::VibrantDark, true),
    ] {
        assert_eq!(Choice::System.is_dark(system), dark);
        assert!(!Choice::Light.is_dark(system));
        assert!(Choice::Dark.is_dark(system));
    }
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn settings_change_the_theme_at_once_and_the_next_launch_keeps_it() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), false, today_date()).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) =
        app.add_window_view(|w, cx| Board::new(db.clone(), vec![], vec![], true, w, cx));
    cx.simulate_resize(size(px(480.), px(1100.)));
    cx.update(|w, cx| board.update(cx, |b, cx| b.navigate_to(Page::Settings, w, cx)));
    // Text fields follow the same theme as the rest of the window.
    let shown = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| {
            w.draw(cx).clear(cx);
            let dark = is_dark(w, cx);
            assert_eq!(Theme::global(cx).is_dark(), dark);
            assert_eq!(
                Theme::global(cx).colors.caret,
                Palette::new(dark).accent.into()
            );
            dark
        })
    };
    assert!(!shown(cx));
    for (label, dark) in [
        ("Dark", true),
        ("System", false),
        ("Light", false),
        ("Dark", true),
    ] {
        let choice = cx.debug_bounds(label).unwrap();
        assert!(choice.left() >= px(0.) && choice.right() <= px(480.));
        cx.simulate_click(choice.center(), Modifiers::default());
        assert_eq!(shown(cx), dark, "{label}");
        assert_eq!(db.preference(Choice::PREFERENCE).as_deref(), Some(label));
    }

    let mut next = TestAppContext::single();
    next.update(gpui_kit::init);
    let (_, cx) = next.add_window_view(|w, cx| Board::new(db, vec![], vec![], true, w, cx));
    assert!(shown(cx));
}
