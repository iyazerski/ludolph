use rune::{El, ScrollSpec, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

use super::settings;
use super::theme::Theme;
use super::widgets::busy;
use crate::app::{PiState, State, Tour, TourStep};
use crate::setup::Status;

const MAX_WIDTH: f32 = 640.0;

pub fn view(s: &State, theme: &'static Theme, layer: &mut Vec<El>) -> El {
    let k = &theme.base;
    let body = match (&s.setup.status, &s.setup.tour) {
        #[cfg(windows)]
        (
            Some(
                status @ (Status::NeedsWsl(_) | Status::NeedsEngine(_) | Status::InstallingEngine),
            ),
            _,
        ) => status_content(status, false, k),
        (_, Some(tour)) => tour_content(s, tour, theme, layer),
        (Some(status), None) => status_content(status, true, k),
        (None, None) => unreachable!("setup view isn't shown without status or tour"),
    };
    col()
        .w_full()
        .h_full()
        .fill(k.c.bg_base)
        .child(el().w_full().h(32.0).window_drag())
        .child(
            col()
                .key("setup-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(
                    col()
                        .w_full()
                        .items_center()
                        .px(32.0)
                        .pt(24.0)
                        .pb(40.0)
                        .child(col().w_full().max_w(MAX_WIDTH).gap(20.0).child(body)),
                ),
        )
}

fn tour_content(s: &State, tour: &Tour, theme: &'static Theme, layer: &mut Vec<El>) -> El {
    let k = &theme.base;
    let pi_ready = s.pi_ready();
    let steps = row()
        .gap(8.0)
        .center_y()
        .children(TourStep::ALL.into_iter().map(|step| {
            let active = tour.step == step;
            let enabled = step == TourStep::Pi || pi_ready;
            Button::new(step.label())
                .variant(if active {
                    ButtonVariant::Neutral
                } else {
                    ButtonVariant::Outline
                })
                .disabled(!enabled)
                .on_press(move |s: &mut State| s.tour_step(step))
                .build(k)
        }));

    let content = match tour.step {
        TourStep::Pi => pi_step(s, k),
        TourStep::Accounts => accounts_step(s, tour, theme, layer),
        TourStep::AgentTools => agent_tools_step(s, tour, theme),
    };

    let mut right = row().gap(10.0).center_y();
    match tour.step {
        TourStep::Pi => {
            if pi_ready {
                right = right.child(
                    Button::new("Continue")
                        .variant(ButtonVariant::Neutral)
                        .on_press(State::tour_next)
                        .build(k),
                );
            }
        }
        TourStep::Accounts => {
            right = right
                .child(
                    Button::new("Back")
                        .variant(ButtonVariant::Outline)
                        .on_press(State::tour_back)
                        .build(k),
                )
                .child(
                    Button::new("Continue")
                        .variant(ButtonVariant::Neutral)
                        .on_press(State::tour_next)
                        .build(k),
                );
        }
        TourStep::AgentTools => {
            right = right
                .child(
                    Button::new("Back")
                        .variant(ButtonVariant::Outline)
                        .on_press(State::tour_back)
                        .build(k),
                )
                .child(
                    Button::new("Start chatting")
                        .variant(ButtonVariant::Neutral)
                        .on_press(State::finish_setup)
                        .build(k),
                );
        }
    }

    let footer = row()
        .w_full()
        .pt(8.0)
        .center_y()
        .gap(10.0)
        .child(
            row()
                .gap(10.0)
                .child(
                    Button::new("Settings")
                        .variant(ButtonVariant::Outline)
                        .on_press(State::open_settings)
                        .build(k),
                )
                .child(
                    Button::new("Skip setup")
                        .variant(ButtonVariant::Outline)
                        .on_press(State::skip_setup)
                        .build(k),
                ),
        )
        .child(el().grow(1.0))
        .child(right);

    col()
        .key(format!("tour-{:?}", tour.step))
        .w_full()
        .gap(20.0)
        .child(steps)
        .child(content)
        .child(footer)
}

fn pi_step(s: &State, k: &Kit) -> El {
    if s.pi_ready() && !matches!(s.setup.status, Some(Status::InstallingPi)) {
        let detail = match &s.setup.pi {
            PiState::Installed(info) => {
                format!("pi {} is installed at {}.", info.version, info.location)
            }
            _ => "pi is installed and ready.".to_owned(),
        };
        return col()
            .w_full()
            .gap(12.0)
            .child(
                text("pi is ready")
                    .font(k.ty.body_medium)
                    .color(k.c.text_base)
                    .wrap(),
            )
            .child(text(detail).font(k.ty.ui).color(k.c.text_muted).wrap());
    }

    match &s.setup.status {
        Some(
            status @ (Status::Checking
            | Status::InstallingPi
            | Status::NeedsPi(_)
            | Status::Failed { .. }),
        ) => status_body(status, true, k),
        _ => status_body(&Status::NeedsPi(None), true, k),
    }
}

fn accounts_step(s: &State, tour: &Tour, theme: &'static Theme, layer: &mut Vec<El>) -> El {
    let k = &theme.base;
    let body = if !s.engine_up {
        starting_engine(k)
    } else {
        settings::accounts_section(&tour.settings, &theme.controls, layer)
    };
    col()
        .w_full()
        .gap(14.0)
        .child(
            text("Sign in to a provider")
                .font(k.ty.body_medium)
                .color(k.c.text_base)
                .wrap(),
        )
        .child(
            text("Connect a model provider account or API key so pi can answer your chats. You can manage providers anytime in Settings > Accounts.")
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .wrap(),
        )
        .child(body)
}

fn agent_tools_step(s: &State, tour: &Tour, theme: &'static Theme) -> El {
    let k = &theme.base;
    let body = if !s.engine_up {
        starting_engine(k)
    } else {
        settings::agent_tools_section(&tour.settings, &theme.controls)
    };
    col()
        .w_full()
        .gap(14.0)
        .child(
            text("Enable agent tools")
                .font(k.ty.body_medium)
                .color(k.c.text_base)
                .wrap(),
        )
        .child(
            text("Choose the extra tools Ludolph loads into your chats. You can change these anytime in Settings > Agent tools.")
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .wrap(),
        )
        .child(body)
}

fn starting_engine(k: &Kit) -> El {
    row()
        .w_full()
        .py(24.0)
        .gap(12.0)
        .center_y()
        .child(busy(18.0, k))
        .child(
            text("Starting Ludolph's engine…")
                .font(k.ty.ui)
                .color(k.c.text_muted),
        )
}

fn status_content(status: &Status, can_dismiss_pi: bool, k: &Kit) -> El {
    let mut footer = row().gap(10.0).child(
        Button::new("Settings")
            .variant(ButtonVariant::Outline)
            .on_press(State::open_settings)
            .build(k),
    );
    if can_dismiss_pi && matches!(status, Status::NeedsPi(_) | Status::Failed { .. }) {
        footer = footer.child(
            Button::new("Skip for now")
                .variant(ButtonVariant::Outline)
                .on_press(State::skip_setup)
                .build(k),
        );
    }
    col()
        .w_full()
        .gap(18.0)
        .child(status_body(status, false, k))
        .child(footer)
}

fn status_body(status: &Status, in_tour: bool, k: &Kit) -> El {
    let (title, description, danger) = match status {
        Status::Checking => (
            if cfg!(windows) {
                "Checking WSL"
            } else {
                "Checking for pi"
            },
            if cfg!(windows) {
                "Looking for Ludolph's engine and pi in your default Linux distribution.".to_owned()
            } else {
                "Looking for pi on your machine.".to_owned()
            },
            false,
        ),
        #[cfg(windows)]
        Status::NeedsWsl(detail) => (
            "Set up Linux for pi",
            format!(
                "Ludolph runs pi and its tools in WSL. Install WSL, restart Windows if asked, then open your Linux distribution to finish creating its user. Come back here and check again.\n\n{detail}"
            ),
            false,
        ),
        #[cfg(windows)]
        Status::NeedsEngine(distribution) => (
            "Set up Ludolph's engine",
            format!(
                "Install the bundled engine in {distribution}? Ludolph will also keep it in sync when you update the Windows app. This stops any running Ludolph chats in that distribution. Your projects, pi settings and chat history stay where they are."
            ),
            false,
        ),
        Status::NeedsPi(Some(distribution)) => (
            "Install pi in WSL",
            format!(
                "Ludolph's engine is installed in {distribution}. Install pi there now (with Node.js 22 if needed), or install it yourself from pi.dev and check again. You can also install pi anytime from Settings > About."
            ),
            false,
        ),
        Status::NeedsPi(None) => (
            "Install pi",
            "Ludolph runs pi coding agents. Install pi now (with Node.js 22 if needed), or install it yourself from pi.dev and check again. You can also install pi anytime from Settings > About."
                .to_owned(),
            false,
        ),
        #[cfg(windows)]
        Status::InstallingEngine => (
            "Setting up the engine",
            "Installing the engine bundled with this version of Ludolph. Waiting for any old engine to stop first."
                .to_owned(),
            false,
        ),
        Status::InstallingPi => (
            "Installing pi",
            "Downloading Node.js 22 if needed and running pi's official installer from pi.dev. This may take a minute."
                .to_owned(),
            false,
        ),
        Status::Failed { message, .. } => ("Setup couldn't finish", message.clone(), true),
        Status::Ready => unreachable!("ready status isn't rendered as a setup blocker"),
    };

    let button = |label: &str, variant: ButtonVariant, action: fn(&mut State)| {
        Button::new(label)
            .variant(variant)
            .on_press(action)
            .build(k)
    };
    let mut actions = row().gap(10.0).center_y();
    match status {
        #[cfg(windows)]
        Status::NeedsWsl(_) => {
            actions = actions
                .child(button(
                    "Install WSL",
                    ButtonVariant::Neutral,
                    State::install_wsl,
                ))
                .child(button(
                    "Check again",
                    ButtonVariant::Outline,
                    State::check_setup,
                ));
        }
        #[cfg(windows)]
        Status::NeedsEngine(_) => {
            actions = actions.child(button(
                "Install engine",
                ButtonVariant::Neutral,
                State::setup_engine,
            ));
        }
        Status::NeedsPi(_) => {
            actions = actions
                .child(button(
                    "Install pi",
                    ButtonVariant::Neutral,
                    State::install_pi,
                ))
                .child(
                    Button::new("pi install instructions")
                        .variant(ButtonVariant::Outline)
                        .on_press_tx(|s: &mut State, tx| s.open_link("https://pi.dev", tx))
                        .build(k),
                );
            #[cfg(windows)]
            {
                actions = actions.child(button(
                    "Open WSL terminal",
                    ButtonVariant::Outline,
                    State::open_wsl_terminal,
                ));
            }
            actions = actions.child(button(
                "Check again",
                ButtonVariant::Outline,
                State::check_setup,
            ));
        }
        Status::Failed { log, .. } => {
            if in_tour || log.is_some() {
                actions = actions.child(button(
                    "Install pi",
                    ButtonVariant::Neutral,
                    State::install_pi,
                ));
            }
            actions = actions.child(button(
                "Try again",
                if in_tour || log.is_some() {
                    ButtonVariant::Outline
                } else {
                    ButtonVariant::Neutral
                },
                State::check_setup,
            ));
            if let Some(log) = log.clone() {
                actions = actions.child(
                    Button::new("Copy log")
                        .variant(ButtonVariant::Outline)
                        .on_press_tx(move |_: &mut State, tx: &mut Tx| tx.copy(log.clone()))
                        .build(k),
                );
            }
        }
        #[cfg(windows)]
        Status::InstallingEngine => actions = actions.child(busy(18.0, k)),
        Status::Checking | Status::InstallingPi => actions = actions.child(busy(18.0, k)),
        Status::Ready => {}
    }

    col()
        .w_full()
        .gap(16.0)
        .child(
            text(title)
                .font(k.ty.body_medium)
                .color(k.c.text_base)
                .wrap(),
        )
        .child(
            text(description)
                .font(k.ty.ui)
                .color(if danger {
                    k.c.danger.fg
                } else {
                    k.c.text_muted
                })
                .wrap(),
        )
        .child(actions)
}
