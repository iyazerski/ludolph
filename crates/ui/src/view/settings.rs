use rune::{Color, El, Icon, SurfaceFit, TextStyle, Tx, col, el, icon, row, text};
use rune_kit::shell::{Sidebar, SidebarRow};
use rune_kit::{
    Button, ButtonVariant, Combobox, ComboboxOption, ControlSize, IconButton, IconButtonVariant,
    Kit, Placement, SegmentedControl, ShortcutRecorder, Switch, TextInput, shortcut_error_message,
};

use super::model_selector::{ModelOption, ModelSelector, model_options};
use super::widgets::{self, busy, dot};
use super::{icons, theme};
use crate::app::{
    Catalog, ModelSelectorState, Outcome, PiState, QR_SIZE, Section, SettingsPage, State, Update,
};
use crate::data::{
    Account, GuiTool, LinkStatus, McpServer, McpState, Model, Notify, Pairing, PromptKind,
    RelayLink, ResourceKind, ReviewModel, SendBehavior, SignInPrompt, ToolStatus, levels_of,
};
use crate::prefs::{Accent, TextSize};

const MAX_WIDTH: f32 = 640.0;
const PAD: f32 = 12.0;
const LABEL: f32 = 170.0;
const CONTROL: f32 = 300.0;
const GROUP_LIST_VISIBLE: usize = 5;
/// The width of a reviewer's number and the gap after it.
const ORDER_W: f32 = 12.0;
const ORDER_GAP: f32 = 10.0;
/// Five 44 pt rows with their dividers, plus half of the sixth row so the list
/// visibly continues alongside its scrollbar.
const GROUP_LIST_MAX_HEIGHT: f32 = GROUP_LIST_VISIBLE as f32 * 45.0 + 22.0;
/// The sidecar picker's id for pi's default model, which follows pi's
/// settings; a model's id has a `/`.
const DEFAULT_MODEL: &str = "default";
/// Cua Driver sets up on macOS only, and macOS runs the app and the engine together.
const COMPUTER_USE: bool = cfg!(target_os = "macos");
/// Only Piron.app has a login item.
const LOGIN_ITEM: bool = cfg!(target_os = "macos");

pub fn view(s: &State, page: &SettingsPage, k: &'static Kit, layer: &mut Vec<El>) -> El {
    let content = match page.section {
        Section::General => col()
            .w_full()
            .gap(12.0)
            .child(loaded(page, k, || group(k, general(s, page, k))))
            .child(group(k, vec![quit(k)])),
        Section::Appearance => group(k, vec![accents(s, k), text_size(s, k)]),
        Section::Providers => loaded(page, k, || providers(s, page, k, layer)),
        Section::AgentTools => loaded(page, k, || agent_tools(page, k, Some((s, layer)))),
        Section::Resources => resources(page, k),
        Section::Mcp => mcp(page, k),
        Section::Phone => loaded(page, k, || phone(page, k)),
        Section::About => about(s, page, k),
    };
    let body = col()
        .w_full()
        .max_w(MAX_WIDTH)
        .gap(12.0)
        .px(24.0)
        .py(20.0)
        .child(
            text(title(page.section))
                .font(k.ty.body_medium)
                .color(k.c.text_base)
                .pl(4.0),
        )
        .child(content);
    // Keyed by section so each one swaps cleanly and opens scrolled to its top.
    widgets::page(
        col()
            .w_full()
            .h_full()
            .scroll(rune::ScrollSpec {
                stick_bottom: false,
            })
            .child(row().w_full().justify_center().child(body)),
        page_key(page.section),
    )
}

pub fn sidebar(page: &SettingsPage, k: &Kit) -> El {
    let back = SidebarRow::new("Back to chats")
        .icon(&icons::BACK)
        .detail("Esc")
        .on_select(|s: &mut State, _| s.close_settings())
        .build(k)
        .key("back");
    Section::ALL
        .into_iter()
        .fold(
            Sidebar::new().label("Settings").header(back),
            |bar, section| {
                bar.child(
                    SidebarRow::new(title(section))
                        .icon(section_icon(section))
                        .selected(page.section == section)
                        .on_select(move |s: &mut State, _| s.show_settings_section(section))
                        .build(k)
                        .key(key(section)),
                )
            },
        )
        .build(k)
}

fn title(section: Section) -> &'static str {
    match section {
        Section::General => "General",
        Section::Appearance => "Appearance",
        Section::Providers => "Model providers",
        Section::AgentTools => "Agent tools",
        Section::Resources => "Skills and extensions",
        Section::Mcp => "MCP servers",
        Section::Phone => "Phone",
        Section::About => "About",
    }
}

fn key(section: Section) -> &'static str {
    match section {
        Section::General => "general",
        Section::Appearance => "appearance",
        Section::Providers => "providers",
        Section::AgentTools => "agent-tools",
        Section::Resources => "resources",
        Section::Mcp => "mcp",
        Section::Phone => "phone",
        Section::About => "about",
    }
}

fn page_key(section: Section) -> &'static str {
    match section {
        Section::General => "settings-general-page",
        Section::Appearance => "settings-appearance-page",
        Section::Providers => "settings-providers-page",
        Section::AgentTools => "settings-agent-tools-page",
        Section::Resources => "settings-resources-page",
        Section::Mcp => "settings-mcp-page",
        Section::Phone => "settings-phone-page",
        Section::About => "settings-about-page",
    }
}

fn section_icon(section: Section) -> &'static Icon {
    match section {
        Section::General => &icons::SLIDERS,
        Section::Appearance => &icons::APPEARANCE,
        Section::Providers => &icons::MODELS,
        Section::AgentTools => &icons::EXTENSIONS,
        Section::Resources => &icons::SKILL,
        Section::Mcp => &icons::MCP,
        Section::Phone => &icons::PHONE,
        Section::About => &icons::INFO,
    }
}

fn loaded(page: &SettingsPage, k: &Kit, content: impl FnOnce() -> El) -> El {
    match (&page.settings, &page.error) {
        (Some(_), _) => content(),
        (None, Some(why)) => failed(k, format!("Couldn't load the settings: {why}")),
        (None, None) => loading(k),
    }
}

fn failed(k: &Kit, why: String) -> El {
    text(why).font(k.ty.ui).color(k.c.text_muted).wrap().pl(4.0)
}

fn loading(k: &Kit) -> El {
    row()
        .w_full()
        .py(24.0)
        .justify_center()
        .child(busy(18.0, k))
}

pub(super) fn accounts_section(page: &SettingsPage, k: &'static Kit, layer: &mut Vec<El>) -> El {
    accounts(page, k, layer)
}

pub(super) fn agent_tools_section(page: &SettingsPage, k: &Kit) -> El {
    loaded(page, k, || agent_tools(page, k, None))
}

/// The setup tour's sign-in step: the providers with credentials, then a way to add one.
fn accounts(page: &SettingsPage, k: &'static Kit, layer: &mut Vec<El>) -> El {
    let list = match &page.accounts.list {
        None => return loading(k),
        Some(Err(why)) => return failed(k, format!("Couldn't list pi's providers: {why}")),
        Some(Ok(list)) => list,
    };
    let cards: Vec<El> = list
        .iter()
        .filter(|a| a.source.is_some())
        .map(|a| {
            let head = provider_head(
                page,
                &a.provider,
                credentials_hint(a),
                Some(sign_out_control(page, a, k)),
                k,
            );
            group(k, vec![head]).key(format!("provider-{}", a.provider))
        })
        .collect();
    let empty = cards.is_empty();
    col()
        .w_full()
        .gap(12.0)
        .children(cards)
        .child(add_provider(page, list, empty, k, layer))
}

fn providers(s: &State, page: &SettingsPage, k: &'static Kit, layer: &mut Vec<El>) -> El {
    let out = col()
        .w_full()
        .gap(12.0)
        .child(group(k, vec![background_model(s, page, k, layer)]));
    let list = match &page.accounts.list {
        None => return out.child(group(k, vec![loading(k)])),
        Some(Err(why)) => {
            return out.child(failed(k, format!("Couldn't list pi's providers: {why}")));
        }
        Some(Ok(list)) => list,
    };
    let cards = provider_cards(s, page, list, k);
    if cards.is_empty() {
        return out.child(add_provider(page, list, true, k, layer));
    }
    // Cards with their models run long, so adding one starts at the top of the list.
    let pending = page.accounts.chosen().map(|c| pending_provider(page, c, k));
    let add = pending
        .is_none()
        .then(|| provider_picker(page, list, Placement::BottomEnd, k, layer));
    let heading = row()
        .w_full()
        .pt(4.0)
        // The button's height, so the heading holds still while the button hides.
        .min_h(32.0)
        .center_y()
        .child(
            text("Your providers")
                .font(k.ty.text_small_medium)
                .color(k.c.text_muted)
                .pl(4.0)
                .grow(1.0),
        )
        .children(add);
    out.child(heading).children(pending).children(cards)
}

/// One card per provider that has credentials or models: its account, then which of its models
/// the chat model picker offers.
fn provider_cards(s: &State, page: &SettingsPage, list: &[Account], k: &Kit) -> Vec<El> {
    let models = s.catalog.ready();
    let by_provider = models.map_or_else(Vec::new, |models| group_by(models, provider_of));
    let mut providers: Vec<&str> = list
        .iter()
        .filter(|a| a.source.is_some())
        .map(|a| a.provider.as_str())
        .collect();
    for (provider, _) in &by_provider {
        if !providers.contains(provider) {
            providers.push(provider);
        }
    }
    providers.sort_by_cached_key(|p| page.accounts.name(p).to_lowercase());

    let picked = page
        .settings
        .as_ref()
        .map_or(&[][..], |v| v.chat_models.as_slice());
    let offered = |id: &str| picked.is_empty() || picked.iter().any(|m| m == id);
    let total_offered = models
        .unwrap_or_default()
        .iter()
        .filter(|m| offered(&m.id))
        .count();

    providers
        .into_iter()
        .map(|provider| {
            let account = list
                .iter()
                .find(|a| a.provider == provider && a.source.is_some());
            let head = provider_head(
                page,
                provider,
                account.and_then(credentials_hint),
                account.map(|a| sign_out_control(page, a, k)),
                k,
            );
            let items = by_provider
                .iter()
                .find(|(p, _)| *p == provider)
                .map_or(&[][..], |(_, items)| items.as_slice());
            let enabled = items.iter().filter(|m| offered(&m.id)).count();
            let note = |says: String| {
                row().w_full().px(PAD).py(12.0).child(
                    text(says)
                        .font(k.ty.text_small)
                        .color(k.c.text_muted)
                        .wrap(),
                )
            };
            let list = if let Catalog::Failed(why) = &s.catalog {
                note(format!("Couldn't load pi's models: {why}"))
            } else if models.is_none() {
                loading(k)
            } else if items.is_empty() {
                note("pi offers no models from this provider.".to_owned())
            } else {
                let rows = items
                    .iter()
                    .map(|m| {
                        let on = offered(&m.id);
                        let name = s.catalog.label(&m.id);
                        let id = m.id.clone();
                        let pick = Switch::new(on)
                            .hide_label()
                            .label(format!("Show {name} in the chat model picker"))
                            // The picker can't be empty, and an empty list offers every model.
                            .disabled(on && total_offered == 1)
                            .on_toggle(move |s: &mut State| s.toggle_chat_model(&id))
                            .build(k);
                        compact(k, &name, None, pick).key(m.id.clone())
                    })
                    .collect();
                let list = divided(k, rows);
                if items.len() > GROUP_LIST_VISIBLE {
                    let key = format!("chat-models-scroll-{provider}");
                    widgets::visible_scroll_bar(k, key, GROUP_LIST_MAX_HEIGHT, list)
                } else {
                    list
                }
            };
            let label = list_label(
                k,
                "Shown in the chat model picker",
                (!items.is_empty()).then(|| format!("{enabled} of {}", items.len())),
            );
            group(k, vec![head, label, list]).key(format!("provider-{provider}"))
        })
        .collect()
}

/// The provider's name with a hint and a control, then its usage limits.
fn provider_head(
    page: &SettingsPage,
    provider: &str,
    hint: Option<String>,
    control: Option<El>,
    k: &Kit,
) -> El {
    let hint = hint.map(|h| text(h).font(k.ty.text_small).color(k.c.text_muted).wrap());
    let name = text(page.accounts.name(provider).to_owned())
        .font(k.ty.ui_medium)
        .color(k.c.text_base)
        .truncate();
    let title = row()
        .w_full()
        .px(PAD)
        .py(10.0)
        .min_h(52.0)
        .center_y()
        .gap(10.0)
        .child(icon(icons::mark(provider), 18.0).color(k.c.icon_base))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(name)
                .children(hint),
        )
        .children(control);
    col()
        .w_full()
        .child(title)
        .children(limits(page, provider, k))
}

fn provider_of(model: &Model) -> &str {
    model.id.split_once('/').map_or("Other", |(p, _)| p)
}

/// Where pi finds credentials outside its own sign-ins, which signing out can't remove.
fn credentials_hint(account: &Account) -> Option<String> {
    match (account.source.as_deref()?, &account.label) {
        ("stored", _) => None,
        (_, Some(label)) => Some(format!("From {label}")),
        ("models_json_key" | "models_json_command", None) => Some("From models.json".to_owned()),
        _ => None,
    }
}

fn sign_out_control(page: &SettingsPage, account: &Account, k: &Kit) -> El {
    let signing_out = page.accounts.signing_out.as_ref();
    if signing_out == Some(&account.provider) {
        return busy(16.0, k);
    }
    if account.source.as_deref() != Some("stored") {
        return el();
    }
    let provider = account.provider.clone();
    Button::new("Sign out")
        .variant(ButtonVariant::Outline)
        .disabled(signing_out.is_some())
        .on_press(move |s: &mut State| s.sign_out(&provider))
        .build(k)
}

fn limits(page: &SettingsPage, provider: &str, k: &Kit) -> Option<El> {
    let limits = page
        .accounts
        .quota
        .get(provider)
        .filter(|q| !q.is_empty())?;
    let now = chrono::Utc::now();
    Some(
        col()
            .w_full()
            .px(PAD)
            .pb(12.0)
            .gap(12.0)
            .children(limits.iter().map(|w| super::details::limit(w, now, k))),
    )
}

/// The card of the provider being added, or a button that adds one below the providers. With no
/// providers yet, the button sits in a card that says so.
fn add_provider(
    page: &SettingsPage,
    list: &[Account],
    empty: bool,
    k: &'static Kit,
    layer: &mut Vec<El>,
) -> El {
    if let Some(chosen) = page.accounts.chosen() {
        return pending_provider(page, chosen, k);
    }
    let button = provider_picker(page, list, Placement::BottomStart, k, layer);
    if !empty {
        return row().w_full().child(button);
    }
    group(
        k,
        vec![
            col()
                .w_full()
                .items_center()
                .px(PAD)
                .py(20.0)
                .gap(10.0)
                .child(
                    text("No providers yet. Add one to start chatting.")
                        .font(k.ty.ui)
                        .color(k.c.text_muted)
                        .wrap(),
                )
                .child(button),
        ],
    )
}

fn provider_picker(
    page: &SettingsPage,
    list: &[Account],
    placement: Placement,
    k: &'static Kit,
    layer: &mut Vec<El>,
) -> El {
    let accounts = &page.accounts;
    let options: Vec<ComboboxOption> = list
        .iter()
        .filter(|a| a.source.is_none())
        .map(|a| {
            let mut option = ComboboxOption::new(a.provider.clone(), a.name.clone());
            option.detail.clone_from(&a.provider);
            option
        })
        .collect();
    Combobox::new("provider", &accounts.picker, &options, |s: &mut State| {
        &mut s
            .settings_state_mut()
            .expect("the picker is on the settings or setup page")
            .accounts
            .picker
    })
    .label("Add provider")
    .search_placeholder("Search providers")
    .trigger(
        Button::new("Add provider")
            .icon(&icons::PLUS)
            .variant(ButtonVariant::Ghost)
            .expanded(accounts.picker.is_open())
            .build(k)
            .key("add-provider"),
    )
    .width(CONTROL)
    .placement(placement)
    .on_choose(|s: &mut State, id, tx: &mut Tx| {
        s.choose_provider(id);
        tx.scroll_into_view("provider-pending");
    })
    .build(k, layer)
}

/// Starts signing in, and keeps the card in view as its steps grow it.
fn start_sign_in(s: &mut State, tx: &mut Tx, api_key: bool) {
    s.start_sign_in(api_key);
    tx.scroll_into_view("provider-pending");
}

/// The provider being added: how to sign in, then the sign-in's steps.
fn pending_provider(page: &SettingsPage, chosen: &Account, k: &Kit) -> El {
    let flow = &page.accounts.sign_in;
    let state = &flow.state;
    let dismiss = IconButton::new(&icons::CLOSE)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label(format!("Cancel adding {}", chosen.name))
        .help("Cancel")
        .on_press(State::dismiss_provider)
        .build(k);
    let mut rows = vec![provider_head(
        page,
        &chosen.provider,
        None,
        Some(dismiss),
        k,
    )];
    if flow.is_running() {
        rows.extend(sign_in(page, k));
    } else if state.result.as_ref().is_some_and(|r| r.signed_in) {
        rows.push(status_row(
            line(k, "Signed in.".to_owned(), k.c.success.fg),
            busy(16.0, k),
        ));
    } else {
        let account = chosen.oauth.then(|| {
            Button::new("Sign in")
                .variant(ButtonVariant::Neutral)
                .on_press_tx(|s: &mut State, tx: &mut Tx| start_sign_in(s, tx, false))
                .build(k)
        });
        let key = chosen.api_key.then(|| {
            Button::new("Use API key")
                .variant(if chosen.oauth {
                    ButtonVariant::Outline
                } else {
                    ButtonVariant::Neutral
                })
                .on_press_tx(|s: &mut State, tx: &mut Tx| start_sign_in(s, tx, true))
                .build(k)
        });
        let says = match state.result.as_ref() {
            Some(failed) => {
                let why = failed.error.as_deref().unwrap_or("pi didn't say why");
                line(k, format!("Couldn't sign in: {why}"), k.c.danger.fg)
            }
            None => {
                let how = match (chosen.oauth, chosen.api_key) {
                    (true, true) => "Sign in with your account or an API key.",
                    (true, false) => "Sign in with your account.",
                    _ => "Sign in with an API key.",
                };
                line(k, how.to_owned(), k.c.text_muted)
            }
        };
        rows.push(status_row(
            says,
            row().gap(8.0).children(key).children(account),
        ));
    }
    group(k, rows).key("provider-pending")
}

fn line(k: &Kit, says: String, color: Color) -> El {
    text(says)
        .font(k.ty.text_small)
        .color(color)
        .wrap()
        .grow(1.0)
        .min_w(0.0)
}

fn sign_in(page: &SettingsPage, k: &Kit) -> Vec<El> {
    let flow = &page.accounts.sign_in;
    let state = &flow.state;
    let cancel = || {
        Button::new("Cancel")
            .variant(ButtonVariant::Outline)
            .on_press(State::close_sign_in)
            .build(k)
    };
    let mut rows: Vec<El> = state
        .note
        .iter()
        .map(|note| {
            row()
                .w_full()
                .px(PAD)
                .py(8.0)
                .child(line(k, note.clone(), k.c.text_muted))
        })
        .collect();
    // pi's browser callback usually wins over a pasted code.
    let pasted = |p: &&SignInPrompt| p.kind != PromptKind::ManualCode || flow.paste;
    if let Some(prompt) = state.prompt.as_ref().filter(pasted) {
        let label = prompt.message.trim_end().trim_end_matches(':');
        if prompt.kind == PromptKind::Select {
            let choices = prompt.options.iter().map(|option| {
                let choice = option.clone();
                Button::new(option.clone())
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut State| s.answer_sign_in(Some(choice.clone())))
                    .build(k)
            });
            rows.push(wide(k, label, col().gap(8.0).items_end().children(choices)));
            rows.push(status_row(el().grow(1.0), cancel()));
            return rows;
        }
        let mut field = TextInput::new(&flow.answer)
            .label(label)
            .placeholder(prompt.placeholder.as_deref().unwrap_or(""))
            .width(Some(CONTROL))
            .on_edit(|s: &mut State| {
                &mut s
                    .settings_state_mut()
                    .expect("the field is on the settings or setup page")
                    .accounts
                    .sign_in
                    .answer
            })
            .on_submit(|s: &mut State, _| s.answer_sign_in(None));
        if prompt.kind != PromptKind::Text {
            field = field.secure();
        }
        rows.push(wide(k, label, field.build(k)));
        let next = Button::new("Continue")
            .variant(ButtonVariant::Neutral)
            .on_press(|s: &mut State| s.answer_sign_in(None))
            .build(k);
        rows.push(status_row(
            el().grow(1.0),
            row().gap(8.0).child(cancel()).child(next),
        ));
        return rows;
    }
    if let Some(device) = &state.device_code {
        let info = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(4.0)
            .child(
                text("Enter this code in your browser")
                    .font(k.ty.ui)
                    .color(k.c.text_base),
            )
            .child(
                text(device.code.clone())
                    .font(k.ty.mono)
                    .color(k.c.text_base)
                    .selectable(true),
            );
        let (code, url) = (device.code.clone(), device.url.clone());
        let buttons = row()
            .gap(8.0)
            .child(cancel())
            .child(
                Button::new("Open page")
                    .variant(ButtonVariant::Outline)
                    .on_press_tx(move |_: &mut State, tx: &mut Tx| drop(tx.open_url(&url)))
                    .build(k),
            )
            .child(
                Button::new("Copy code")
                    .variant(ButtonVariant::Neutral)
                    .on_press_tx(move |_: &mut State, tx: &mut Tx| tx.copy(code.clone()))
                    .build(k),
            );
        rows.push(status_row(info, buttons));
        return rows;
    }
    let (says, paste) = match &state.browser {
        Some(_) => (
            "Finish signing in in your browser.",
            state.prompt.is_some().then(|| {
                Button::new("Paste code")
                    .variant(ButtonVariant::Ghost)
                    .on_press(State::paste_sign_in_code)
                    .build(k)
            }),
        ),
        None => ("Signing in…", None),
    };
    rows.push(status_row(
        line(k, says.to_owned(), k.c.text_base),
        row().gap(8.0).children(paste).child(cancel()),
    ));
    rows
}

fn resources(page: &SettingsPage, k: &Kit) -> El {
    let list = match &page.resources {
        None => return loading(k),
        Some(Err(why)) => {
            return failed(
                k,
                format!("Couldn't list pi's skills and extensions: {why}"),
            );
        }
        Some(Ok(list)) => list,
    };
    let kinds = [
        (ResourceKind::Skills, "Skills", "skills"),
        (ResourceKind::Extensions, "Extensions", "extensions"),
    ];
    let mut out = col().w_full().gap(12.0);
    let mut any = false;
    for (kind, label, kind_id) in kinds {
        let groups = group_by(list.iter().filter(|r| r.kind == kind), |r| r.group.as_str());
        if groups.is_empty() {
            continue;
        }
        any = true;
        out = out.child(caption(k, label));
        for (source, items) in groups {
            let enabled = items.iter().filter(|r| r.enabled).count();
            let rows = items
                .iter()
                .map(|r| {
                    let path = r.path.clone();
                    let pick = Switch::new(r.enabled)
                        .hide_label()
                        .label(format!("Load {}", r.name))
                        .disabled(page.resource_saving)
                        .on_toggle(move |s: &mut State| s.toggle_resource(kind, &path))
                        .build(k);
                    compact(k, &r.name, None, pick).key(r.path.clone())
                })
                .collect();
            let label = list_label(k, source, Some(format!("{enabled} of {}", items.len())))
                // A long path truncates.
                .help(source);
            out = out.child(
                group(k, vec![label, divided(k, rows)]).key(format!("resource-{kind_id}-{source}")),
            );
        }
    }
    if !any {
        return failed(k, "No skills or extensions found.".to_owned());
    }
    out
}

fn mcp(page: &SettingsPage, k: &Kit) -> El {
    let state = &page.mcp;
    let list = match &state.list {
        None => return loading(k),
        Some(Err(why)) => {
            return col()
                .w_full()
                .gap(10.0)
                .child(failed(k, format!("Couldn't list pi's MCP servers: {why}")))
                .child(
                    row().pl(4.0).child(
                        Button::new("Try again")
                            .variant(ButtonVariant::Outline)
                            .disabled(state.op.is_busy() || state.sign_in.is_running())
                            .on_press(State::load_mcp_servers)
                            .build(k),
                    ),
                );
        }
        Some(Ok(list)) => list,
    };

    let mut out = col().w_full().gap(12.0);
    if !list.errors.is_empty() {
        let rows = list
            .errors
            .iter()
            .map(|err| {
                row()
                    .w_full()
                    .px(PAD)
                    .py(8.0)
                    .child(line(k, err.clone(), k.c.danger.fg))
            })
            .collect();
        out = out.child(group(k, rows));
    }

    if list.servers.is_empty() {
        if list.errors.is_empty() {
            out = out
                .child(failed(
                    k,
                    "No MCP servers configured. Add them to ~/.pi/agent/mcp.json.".to_owned(),
                ))
                .child(
                    row().pl(4.0).child(
                        Button::new("Refresh")
                            .variant(ButtonVariant::Outline)
                            .disabled(state.op.is_busy() || state.sign_in.is_running())
                            .on_press(State::load_mcp_servers)
                            .build(k),
                    ),
                );
        }
        return out;
    }

    let enabled = list.servers.iter().filter(|s| s.enabled).count();
    let header_action = if state.op.is_loading() {
        busy(14.0, k)
    } else {
        Button::new("Refresh")
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Regular)
            .disabled(state.op.is_busy() || state.sign_in.is_running())
            .on_press(State::load_mcp_servers)
            .build(k)
    };
    let header = row()
        .w_full()
        .px(PAD)
        .py(6.0)
        .center_y()
        .gap(8.0)
        .child(
            text(format!("{enabled} of {} enabled", list.servers.len()))
                .font(k.ty.text_small_medium)
                .color(k.c.text_muted)
                .grow(1.0)
                .min_w(0.0),
        )
        .child(header_action);

    let mut rows = Vec::with_capacity(list.servers.len());
    for server in &list.servers {
        rows.push(mcp_row(page, server, k));
        let active_for_server =
            state.sign_in.state.provider.as_deref() == Some(server.name.as_str());
        if active_for_server {
            rows.extend(mcp_sign_in_rows(page, &server.name, k));
        }
    }

    out.child(
        col()
            .key("mcp-servers")
            .w_full()
            .radius(k.radius.lg)
            .fill(k.c.layer_01)
            .border(1.0, k.c.border_muted)
            .child(header)
            .child(el().w_full().h(1.0).fill(k.c.border_muted))
            .child(divided(k, rows)),
    )
}

fn mcp_row(page: &SettingsPage, server: &McpServer, k: &Kit) -> El {
    let mcp = &page.mcp;
    let signing_in_any = mcp.sign_in.is_running();
    let signing_in_this =
        signing_in_any && mcp.sign_in.state.provider.as_deref() == Some(&server.name);
    let signing_out_this = mcp.op.signing_out(&server.name);
    let busy_all = signing_in_any || mcp.op.is_busy();

    let status = mcp_status(server, k);
    let top = row()
        .w_full()
        .center_y()
        .gap(8.0)
        .child(
            text(server.name.clone())
                .font(k.ty.ui)
                .color(k.c.text_base)
                .truncate(),
        )
        .child(status);

    let subtitle = match (&server.auth_provider, server.state) {
        (Some(provider), McpState::NeedsAuth) => {
            format!(
                "Sign in to {provider} under Accounts · {}",
                server.transport
            )
        }
        (Some(provider), _) => format!("Uses {provider} account · {}", server.transport),
        (None, _) => server.transport.clone(),
    };
    let mut info = col().grow(1.0).min_w(0.0).gap(2.0).child(top).child(
        text(subtitle)
            .font(k.ty.text_small)
            .color(k.c.text_muted)
            .truncate()
            .help(server.transport.clone()),
    );
    if server.state == McpState::Failed
        && let Some(err) = server.error.as_deref().filter(|e| !e.trim().is_empty())
    {
        let first = err.lines().next().unwrap_or(err).trim();
        info = info.child(
            text(first.to_owned())
                .font(k.ty.text_small)
                .color(k.c.danger.fg)
                .wrap()
                .help(err.to_owned()),
        );
    }

    let mut controls = row().center_y().gap(8.0);
    if server.oauth && server.auth_provider.is_none() {
        if signing_out_this {
            controls = controls.child(busy(16.0, k));
        } else if !signing_in_this {
            if server.enabled && server.state == McpState::NeedsAuth {
                if server.has_stored_auth {
                    let name = server.name.clone();
                    controls = controls.child(
                        Button::new("Sign out")
                            .variant(ButtonVariant::Outline)
                            .disabled(busy_all)
                            .on_press(move |s: &mut State| s.mcp_sign_out(&name))
                            .build(k),
                    );
                }
                let name = server.name.clone();
                controls = controls.child(
                    Button::new("Sign in")
                        .variant(ButtonVariant::Neutral)
                        .disabled(busy_all)
                        .on_press(move |s: &mut State| s.start_mcp_sign_in(&name, false))
                        .build(k),
                );
            } else if server.enabled && server.has_stored_auth {
                let reauth_name = server.name.clone();
                let out_name = server.name.clone();
                controls = controls
                    .child(
                        Button::new("Re-auth")
                            .variant(ButtonVariant::Outline)
                            .help("Sign in again in your browser")
                            .disabled(busy_all)
                            .on_press(move |s: &mut State| s.start_mcp_sign_in(&reauth_name, true))
                            .build(k),
                    )
                    .child(
                        Button::new("Sign out")
                            .variant(ButtonVariant::Outline)
                            .disabled(busy_all)
                            .on_press(move |s: &mut State| s.mcp_sign_out(&out_name))
                            .build(k),
                    );
            } else if !server.enabled && server.has_stored_auth {
                let name = server.name.clone();
                controls = controls.child(
                    Button::new("Sign out")
                        .variant(ButtonVariant::Outline)
                        .disabled(busy_all)
                        .on_press(move |s: &mut State| s.mcp_sign_out(&name))
                        .build(k),
                );
            }
        }
    }

    let toggle_name = server.name.clone();
    let toggle = Switch::new(server.enabled)
        .hide_label()
        .label(format!("Enable {}", server.name))
        .disabled(busy_all)
        .on_toggle(move |s: &mut State| s.toggle_mcp_server(&toggle_name))
        .build(k);
    controls = controls.child(toggle);

    status_row(info, controls).key(format!("mcp-{}", server.name))
}

fn mcp_status(server: &McpServer, k: &Kit) -> El {
    let mut badge = row().center_y().gap(5.0);
    if !server.enabled || server.state == McpState::Disabled {
        return badge
            .child(dot(k.c.icon_muted))
            .child(text("Disabled").font(k.ty.text_small).color(k.c.text_muted));
    }
    match server.state {
        McpState::Connected => {
            let count = if server.tools.len() == 1 {
                "1 tool".to_owned()
            } else {
                format!("{} tools", server.tools.len())
            };
            badge = badge
                .child(dot(k.c.success.icon))
                .child(text(count).font(k.ty.text_small).color(k.c.text_muted));
            if !server.tools.is_empty() {
                badge = badge.help(server.tools.join(", "));
            }
            badge
        }
        McpState::NeedsAuth => badge.child(dot(k.c.warning.icon)).child(
            text("Needs sign-in")
                .font(k.ty.text_small)
                .color(k.c.warning.fg),
        ),
        McpState::Failed => badge
            .child(dot(k.c.danger.icon))
            .child(text("Failed").font(k.ty.text_small).color(k.c.danger.fg)),
        McpState::Connecting => badge.child(busy(12.0, k)).child(
            text("Connecting…")
                .font(k.ty.text_small)
                .color(k.c.text_muted),
        ),
        McpState::Disconnected | McpState::Closed | McpState::Disabled | McpState::Unknown => {
            badge.child(dot(k.c.icon_muted)).child(
                text("Disconnected")
                    .font(k.ty.text_small)
                    .color(k.c.text_muted),
            )
        }
    }
}

fn mcp_sign_in_rows(page: &SettingsPage, server: &str, k: &Kit) -> Vec<El> {
    let flow = &page.mcp.sign_in;
    let state = &flow.state;
    if let Some(result) = &state.result {
        let notice = if result.signed_in {
            line(k, format!("Signed in to {server}."), k.c.success.fg)
        } else {
            let why = result.error.as_deref().unwrap_or("pi didn't say why");
            line(k, format!("Couldn't sign in: {why}"), k.c.danger.fg)
        };
        return vec![status_row(notice, el())];
    }

    let cancel = || {
        Button::new("Cancel")
            .variant(ButtonVariant::Outline)
            .on_press(State::close_mcp_sign_in)
            .build(k)
    };
    if flow.paste
        && let Some(prompt) = &state.prompt
    {
        let label = prompt.message.trim_end().trim_end_matches(':');
        let field = TextInput::new(&flow.answer)
            .label(label)
            .placeholder(
                prompt
                    .placeholder
                    .as_deref()
                    .unwrap_or("http://127.0.0.1:.../callback?code=..."),
            )
            .width(Some(CONTROL))
            .on_edit(|s: &mut State| {
                &mut s
                    .settings_page_mut()
                    .expect("the field is on the settings page")
                    .mcp
                    .sign_in
                    .answer
            })
            .on_submit(|s: &mut State, _| s.answer_mcp_sign_in())
            .build(k);
        let next = Button::new("Continue")
            .variant(ButtonVariant::Neutral)
            .on_press(State::answer_mcp_sign_in)
            .build(k);
        return vec![
            wide(k, label, field),
            status_row(el().grow(1.0), row().gap(8.0).child(cancel()).child(next)),
        ];
    }

    let mut buttons = row().gap(8.0);
    let says = if let Some(url) = &state.browser {
        let page_url = url.clone();
        buttons = buttons.child(
            Button::new("Open page")
                .variant(ButtonVariant::Outline)
                .on_press_tx(move |_: &mut State, tx: &mut Tx| drop(tx.open_url(&page_url)))
                .build(k),
        );
        if state.prompt.is_some() {
            buttons = buttons.child(
                Button::new("Paste URL")
                    .variant(ButtonVariant::Ghost)
                    .on_press(State::paste_mcp_redirect_url)
                    .build(k),
            );
        }
        "Finish signing in in your browser."
    } else {
        "Signing in…"
    };
    buttons = buttons.child(cancel());
    vec![status_row(line(k, says.to_owned(), k.c.text_base), buttons)]
}

fn accents(s: &State, k: &Kit) -> El {
    let current = s.prefs.borrow().accent;
    let choices = row()
        .role("radiogroup")
        .label("Accent color")
        .gap(8.0)
        .children(Accent::ALL.map(|accent| {
            let color = theme::get(accent).base.c.bg_accent;
            el().key(accent.name())
                .role("radio")
                .label(accent.name())
                .checked(current == accent)
                .focusable(true)
                .focus_ring(2.0, 2.0, k.c.border_focus)
                .size(28.0, 28.0)
                .radius(14.0)
                .border(
                    2.0,
                    if current == accent {
                        color
                    } else {
                        Color::TRANSPARENT
                    },
                )
                .child(el().size(18.0, 18.0).radius(9.0).fill(color).a11y_hidden())
                .items_center()
                .justify_center()
                .help(accent.name())
                .on_press(move |s: &mut State| {
                    s.prefs.borrow_mut().accent = accent;
                    s.save_prefs();
                })
        }));
    compact(k, "Accent color", None, choices)
}

fn text_size(s: &State, k: &Kit) -> El {
    let current = s.prefs.borrow().text_size;
    let picker = SegmentedControl::new(
        &TextSize::ALL.map(TextSize::name),
        TextSize::ALL.iter().position(|&size| size == current),
    )
    .width(Some(CONTROL))
    .on_pick(|s: &mut State, i, _| s.set_text_size(TextSize::ALL[i]))
    .build(k);
    wide(k, "Text size", picker)
}

fn general(s: &State, page: &SettingsPage, k: &Kit) -> Vec<El> {
    let at_login = page.settings.as_ref().is_some_and(|s| s.open_at_login);
    let expanded = page.settings.as_ref().is_some_and(|s| s.expand_tools);
    let tools = wide(
        k,
        "Tool calls",
        SegmentedControl::new(&["Collapsed", "Expanded"], Some(usize::from(expanded)))
            .width(Some(CONTROL))
            .on_pick(|s: &mut State, i, _| s.change_settings(|v| v.expand_tools = i == 1))
            .build(k),
    );
    let login = LOGIN_ITEM.then(|| {
        compact(
            k,
            "Open at login",
            None,
            Switch::new(at_login)
                .hide_label()
                .label("Open at login")
                .on_toggle(|s: &mut State| {
                    s.change_settings(|v| v.open_at_login = !v.open_at_login)
                })
                .build(k),
        )
    });
    let shortcut = wide(
        k,
        "Quick window",
        ShortcutRecorder::new("shortcut", &page.shortcut, |s: &mut State| {
            &mut s
                .settings_page_mut()
                .expect("the recorder is on the settings page")
                .shortcut
        })
        .label("Show the quick window")
        .on_change(|s: &mut State, shortcut, _| s.change_shortcut(shortcut))
        .error_message(shortcut_error_message)
        .width(CONTROL)
        .build(k),
    );
    std::iter::once(shortcut)
        .chain(login)
        .chain([
            tools,
            wide(
                k,
                "Send while working",
                SegmentedControl::new(
                    &["Queue", "Steer"],
                    Some(usize::from(page.settings.as_ref().is_some_and(
                        |settings| settings.send_behavior == SendBehavior::Steer,
                    ))),
                )
                .width(Some(CONTROL))
                .on_pick(|s: &mut State, index, _| {
                    s.change_settings(|settings| {
                        settings.send_behavior = if index == 0 {
                            SendBehavior::Queue
                        } else {
                            SendBehavior::Steer
                        };
                    })
                })
                .build(k),
            ),
        ])
        .chain(unregistered(s, page, k))
        .collect()
}

fn quit(k: &Kit) -> El {
    compact(
        k,
        "Quit Piron",
        Some("Closes the windows. The engine keeps running for the phone until you log out."),
        Button::new("Quit")
            .variant(ButtonVariant::Outline)
            .shortcut("⌘Q")
            .on_press_tx(|_: &mut State, tx| tx.quit())
            .build(k),
    )
}

fn unregistered(s: &State, page: &SettingsPage, k: &Kit) -> Option<El> {
    let saved = s.prefs.borrow().shortcut.is_some();
    if !saved || s.hotkey.get().is_some() || page.shortcut.is_recording() {
        return None;
    }
    Some(
        row().w_full().px(PAD).py(8.0).child(
            text("Another app uses this shortcut. Record another to use the quick window.")
                .font(k.ty.text_small)
                .color(k.c.text_muted)
                .wrap(),
        ),
    )
}

fn background_model(s: &State, page: &SettingsPage, k: &Kit, layer: &mut Vec<El>) -> El {
    let current = page
        .settings
        .as_ref()
        .and_then(|v| v.sidecar_model.as_deref());
    let default_id = s.catalog.default_model();
    let default_label = default_id
        .map(|id| format!("{} (default)", s.catalog.label(id)))
        .unwrap_or_else(|| "Default model".to_owned());
    let mut options =
        vec![ModelOption::new(DEFAULT_MODEL, default_label).mark(default_id.map(str::to_owned))];
    if let Some(models) = s.catalog.ready() {
        options.extend(model_options(models, false));
    }
    let picker = ModelSelector::new("sidecar", &page.model, &options, |s: &mut State| {
        s.settings_page_mut().map(|p| &mut p.model)
    })
    .label("Background model")
    .current_model(Some(current.unwrap_or(DEFAULT_MODEL)))
    .mark_model(current.or(default_id))
    .placeholder(missing_model(s, current))
    .placement(Placement::BottomEnd)
    .trigger_width(CONTROL)
    .on_choose_model(|s: &mut State, id, _| {
        let model = (id != DEFAULT_MODEL).then(|| id.to_owned());
        s.change_settings(|v| v.sidecar_model = model);
    })
    .build(k, layer);
    with_hint(
        wide(k, "Background model", picker),
        k,
        "Names chats and cleans up dictation.",
    )
}

/// What a picker shows when its saved model isn't among the options, e.g. after a sign-out.
fn missing_model(s: &State, model: Option<&str>) -> String {
    match (model, s.catalog.ready()) {
        (None, _) => String::new(),
        (Some(model), Some(_)) => format!("{model} (unavailable)"),
        (Some(model), None) => model.to_owned(),
    }
}

fn caption(k: &Kit, title: &str) -> El {
    text(title.to_owned())
        .font(k.ty.text_small_medium)
        .color(k.c.text_muted)
        .pl(4.0)
        .pt(8.0)
}

fn gui_model(s: &State, page: &SettingsPage, k: &Kit, layer: &mut Vec<El>) -> El {
    let settings = page.settings.as_ref();
    let current = settings.and_then(|v| v.gui_model.as_deref());
    let default_id = s.catalog.default_model();
    let models = s.catalog.ready().unwrap_or_default();
    let default_has_reasoning = default_id.is_some_and(|id| levels_of(models, id).len() > 1);
    let default_label = default_id
        .map(|id| format!("{} (default)", s.catalog.label(id)))
        .unwrap_or_else(|| "Default model".to_owned());
    let mut options = vec![
        ModelOption::new(DEFAULT_MODEL, default_label)
            .mark(default_id.map(str::to_owned))
            .has_reasoning(default_has_reasoning),
    ];
    options.extend(model_options(models, true));

    let effective = current.or(default_id);
    let levels = effective.map_or(&[][..], |model| levels_of(models, model));
    // The extension's default, when the setting is unset.
    let saved_thinking = settings
        .and_then(|v| v.gui_thinking.as_deref())
        .unwrap_or("medium");
    let chosen_thinking = levels
        .iter()
        .find(|l| l.as_str() == saved_thinking)
        .or_else(|| levels.iter().find(|l| l.as_str() == "medium"))
        .or_else(|| levels.first())
        .map(String::as_str);

    let tools = if COMPUTER_USE {
        "Browser and computer use"
    } else {
        "Browser use"
    };
    let picker = ModelSelector::new("gui-model", &page.gui_model, &options, |s: &mut State| {
        s.settings_page_mut().map(|p| &mut p.gui_model)
    })
    .label(format!("{tools} model"))
    .current_model(Some(current.unwrap_or(DEFAULT_MODEL)))
    .mark_model(effective)
    .placeholder(missing_model(s, current))
    .reasoning(levels, chosen_thinking)
    .placement(Placement::BottomEnd)
    .trigger_width(CONTROL)
    .on_choose_model(|s: &mut State, id, _| {
        let model = (id != DEFAULT_MODEL).then(|| id.to_owned());
        let effective = model
            .as_deref()
            .or_else(|| s.catalog.default_model())
            .map(str::to_owned);
        let supported: Vec<String> = effective
            .as_deref()
            .and_then(|m| s.catalog.ready().map(|all| levels_of(all, m).to_vec()))
            .unwrap_or_default();
        s.change_settings(|v| {
            v.gui_model = model;
            if let Some(thinking) = v.gui_thinking.as_deref()
                && !supported.iter().any(|l| l == thinking)
            {
                v.gui_thinking = None;
            }
        });
    })
    .on_choose_reasoning(|s: &mut State, level| {
        let level = level.to_owned();
        s.change_settings(|v| v.gui_thinking = Some(level));
    })
    .build(k, layer);
    with_hint(
        wide(k, "Model", picker),
        k,
        if COMPUTER_USE {
            "Runs browser and computer tasks for the agent."
        } else {
            "Runs browser tasks for the agent."
        },
    )
}

/// The saved reviewers in the order chats try them, then a button that adds one.
fn reviewers(s: &State, page: &SettingsPage, k: &Kit, layer: &mut Vec<El>) -> Vec<El> {
    let saved = page
        .settings
        .as_ref()
        .map_or(&[][..], |v| v.second_opinion_reviewers.as_slice());
    let models = s.catalog.ready().unwrap_or_default();
    // Reviewers think through the work, and a model can review only once.
    let choices = |current: Option<&str>| {
        model_options(
            models.iter().filter(|m| {
                let taken = saved.iter().any(|r| r.model == m.id) && current != Some(&m.id);
                !m.reasoning_levels.is_empty() && !taken
            }),
            true,
        )
    };
    let mut rows: Vec<El> = saved
        .iter()
        .enumerate()
        .map(|(index, peer)| {
            let options = choices(Some(&peer.model));
            reviewer(s, page, k, layer, &options, peer, index, saved.len() > 1)
        })
        .collect();
    rows.push(add_reviewer(s, page, k, layer, &choices(None), saved.len()));
    rows
}

#[expect(clippy::too_many_arguments, reason = "a row of the reviewer list")]
fn reviewer(
    s: &State,
    page: &SettingsPage,
    k: &Kit,
    layer: &mut Vec<El>,
    options: &[ModelOption],
    peer: &ReviewModel,
    index: usize,
    numbered: bool,
) -> El {
    let closed = ModelSelectorState::default();
    let state = page.reviewers.get(index).unwrap_or(&closed);
    let levels = levels_of(s.catalog.ready().unwrap_or_default(), &peer.model);
    let thinking = Some(peer.thinking.as_str()).filter(|level| levels.iter().any(|l| l == level));
    let name = s.catalog.label(&peer.model);
    let picker = ModelSelector::new(
        format!("review-{index}"),
        state,
        options,
        reviewer_state(index),
    )
    .label(format!("Reviewer {}: {name}", index + 1))
    .current_model(Some(&peer.model))
    .mark_model(Some(&peer.model))
    .placeholder(missing_model(s, Some(&peer.model)))
    .reasoning(levels, thinking)
    .placement(Placement::BottomStart)
    .on_choose_model(move |s: &mut State, id, _| {
        let Some(picked) = review_model(s, id) else {
            return;
        };
        s.change_settings(|v| {
            if let Some(reviewer) = v.second_opinion_reviewers.get_mut(index) {
                *reviewer = picked;
            }
        });
    })
    .on_choose_reasoning(move |s: &mut State, level| set_thinking(s, index, level))
    .build(k, layer);
    let remove = IconButton::new(&icons::CLOSE)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label(format!("Remove {name}"))
        .help("Remove")
        .on_press(move |s: &mut State| {
            s.change_settings(|v| {
                if index < v.second_opinion_reviewers.len() {
                    v.second_opinion_reviewers.remove(index);
                }
            });
        })
        .build(k);
    row()
        .w_full()
        .px(PAD)
        .py(8.0)
        .min_h(44.0)
        .center_y()
        .gap(ORDER_GAP)
        .children(numbered.then(|| {
            text(format!("{}", index + 1))
                .font(k.ty.text_small)
                .color(k.c.text_muted)
                .w(ORDER_W)
        }))
        .child(picker)
        .child(el().grow(1.0))
        .child(remove)
        .key(format!("reviewer-{}", peer.model))
}

fn add_reviewer(
    s: &State,
    page: &SettingsPage,
    k: &Kit,
    layer: &mut Vec<El>,
    options: &[ModelOption],
    index: usize,
) -> El {
    let closed = ModelSelectorState::default();
    let state = page.reviewers.get(index).unwrap_or(&closed);
    let picker = ModelSelector::new(
        format!("review-{index}"),
        state,
        options,
        reviewer_state(index),
    )
    .label("Add reviewer")
    .placeholder("Add reviewer")
    .empty_message(match &s.catalog {
        Catalog::Ready(_) => "No other models with reasoning levels.".to_owned(),
        Catalog::Failed(why) => format!("Couldn't load models: {why}"),
        Catalog::Unloaded | Catalog::Loading { .. } => "Loading models…".to_owned(),
    })
    .action(&icons::PLUS)
    .placement(Placement::BottomStart)
    .on_choose_model(|s: &mut State, id, _| {
        if let Some(picked) = review_model(s, id) {
            s.change_settings(|v| v.second_opinion_reviewers.push(picked));
        }
    })
    // After a pick, the new reviewer's row takes this picker's state and shows its effort.
    .on_choose_reasoning(move |s: &mut State, level| set_thinking(s, index, level))
    .build(k, layer);
    // Lines the button's icon up with the reviewers' model marks, past their numbers if any.
    let numbered = index > 1;
    let indent = if numbered { ORDER_W + ORDER_GAP } else { 0.0 };
    row()
        .w_full()
        .pl(PAD - 2.0 + indent)
        .pr(PAD)
        .py(8.0)
        .min_h(44.0)
        .center_y()
        .child(picker)
}

/// The picker state for the reviewer row at `index`; the add button's comes after the reviewers'.
fn reviewer_state(index: usize) -> impl Fn(&mut State) -> Option<&mut ModelSelectorState> {
    move |s: &mut State| {
        let page = s.settings_page_mut()?;
        if page.reviewers.len() <= index {
            page.reviewers
                .resize_with(index + 1, ModelSelectorState::default);
        }
        Some(&mut page.reviewers[index])
    }
}

fn set_thinking(s: &mut State, index: usize, level: &str) {
    s.change_settings(|v| {
        if let Some(reviewer) = v.second_opinion_reviewers.get_mut(index) {
            reviewer.thinking = level.to_owned();
        }
    });
}

/// `model` as a reviewer, at medium reasoning when it has that level.
fn review_model(s: &State, model: &str) -> Option<ReviewModel> {
    let levels = levels_of(s.catalog.ready().unwrap_or_default(), model);
    let thinking = levels
        .iter()
        .find(|level| level.as_str() == "medium")
        .or_else(|| levels.first())?;
    Some(ReviewModel {
        model: model.to_owned(),
        thinking: thinking.clone(),
    })
}

/// Each tool's group shows its model pickers while it's on. The setup tour leaves `pickers` out,
/// since it has no model list yet.
fn agent_tools(page: &SettingsPage, k: &Kit, mut pickers: Option<(&State, &mut Vec<El>)>) -> El {
    let on = |get: fn(&crate::data::Settings) -> bool| page.settings.as_ref().is_some_and(get);
    let routing = compact(
        k,
        "Tool routing",
        Some("Points the agent to the right tool for each job."),
        Switch::new(on(|v| v.tool_routing))
            .hide_label()
            .label("Tool routing")
            .on_toggle(|s: &mut State| s.change_settings(|v| v.tool_routing = !v.tool_routing))
            .build(k),
    );

    let second_opinion = on(|v| v.second_opinion);
    let saved = page
        .settings
        .as_ref()
        .map_or(0, |v| v.second_opinion_reviewers.len());
    let about = "Lets the agent ask another model to review its plans and changes.";
    let hint = match (second_opinion, saved) {
        (false, _) | (true, 1) => about.to_owned(),
        // pi loads the tool only once it has a reviewer.
        (true, 0) if pickers.is_some() => format!("{about} Add a reviewer to start."),
        (true, 0) => format!("{about} Add a reviewer in Settings to start."),
        (true, _) => format!(
            "{about} Chats try reviewers in order, from another model family first, such as GPT for a Claude chat."
        ),
    };
    let mut review = vec![compact(
        k,
        "Second opinion",
        Some(&hint),
        Switch::new(second_opinion)
            .hide_label()
            .label("Second opinion")
            .on_toggle(|s: &mut State| s.change_settings(|v| v.second_opinion = !v.second_opinion))
            .build(k),
    )];
    if second_opinion && let Some((s, layer)) = &mut pickers {
        review.extend(reviewers(s, page, k, layer));
    }

    let mut gui = gui_tool(page, k, GuiTool::Browser);
    if COMPUTER_USE {
        gui.extend(gui_tool(page, k, GuiTool::Computer));
    }
    if on(|v| v.browser_use || v.computer_use)
        && let Some((s, layer)) = &mut pickers
    {
        gui.push(gui_model(s, page, k, layer));
    }
    if let Some(why) = &page.tools.failed {
        gui.push(error_line(k, format!("Couldn't check the tools: {why}")));
    }

    col()
        .w_full()
        .gap(12.0)
        .child(group(k, vec![routing]))
        .child(group(k, review))
        .child(group(k, gui))
}

fn gui_tool(page: &SettingsPage, k: &Kit, tool: GuiTool) -> Vec<El> {
    let (label, about, install, done) = match tool {
        GuiTool::Browser => (
            "Browser use",
            "Lets the agent use Chrome.",
            if COMPUTER_USE {
                "Install browse from opencode.ai? It then opens Chrome to add its extension."
            } else {
                "Install browse from opencode.ai? You then add its Chrome extension and enter a code."
            },
            "browse is connected to your browser.",
        ),
        GuiTool::Computer => (
            "Computer use",
            "Lets the agent use Mac apps.",
            "Install Cua Driver from cua.ai? It then asks for Accessibility and Screen Recording.",
            "Cua Driver is ready.",
        ),
    };
    let tools = &page.tools;
    let on = page.settings.as_ref().is_some_and(|v| v.gui_tool(tool));
    let status = tools.status.and_then(|all| all.get(tool));
    let hint = match status {
        Some(ToolStatus::NeedsPermissions) => "Needs Accessibility and Screen Recording.",
        Some(ToolStatus::Unpaired) => "Needs its Chrome extension.",
        _ => about,
    };
    let control = if tools.running == Some(tool) {
        busy(16.0, k)
    } else {
        Switch::new(on)
            .hide_label()
            .label(label)
            // Turning it on may install it, so wait until the status says whether it must.
            .disabled(status.is_none() || tools.running.is_some() || tools.pairing.is_some())
            .on_toggle(move |s: &mut State| s.toggle_gui_tool(tool))
            .build(k)
    };
    let mut rows = vec![compact(k, label, Some(hint), control)];
    if tools.confirm == Some(tool) {
        let buttons = row()
            .gap(8.0)
            .child(
                Button::new("Cancel")
                    .variant(ButtonVariant::Outline)
                    .on_press(State::cancel_gui_setup)
                    .build(k),
            )
            .child(
                Button::new("Install")
                    .variant(ButtonVariant::Neutral)
                    .on_press(move |s: &mut State| s.set_up_gui_tool(tool))
                    .build(k),
            );
        let question = text(install.to_owned())
            .font(k.ty.ui)
            .color(k.c.text_base)
            .wrap()
            .grow(1.0)
            .min_w(0.0);
        rows.push(status_row(question, buttons));
    }
    if let Some(pairing) = tools.pairing.as_ref().filter(|_| tool == GuiTool::Browser) {
        let code = pairing.code.clone();
        let buttons = row()
            .gap(8.0)
            .child(
                Button::new("Cancel")
                    .variant(ButtonVariant::Outline)
                    .on_press(State::cancel_gui_setup)
                    .build(k),
            )
            .child(
                Button::new("Copy code")
                    .variant(ButtonVariant::Neutral)
                    .on_press_tx(move |_: &mut State, tx: &mut Tx| tx.copy(code.clone()))
                    .build(k),
            );
        let code = text(format!("Code: {}", pairing.code))
            .font(k.ty.ui)
            .color(k.c.text_base)
            .wrap()
            .grow(1.0)
            .min_w(0.0);
        rows.push(with_hint(
            status_row(code, buttons),
            k,
            "Add browse from the Chrome Web Store, then enter the code on its page. If it's already added, open its options and choose Pair with a code.",
        ));
    }
    match &tools.outcome {
        Some((ended, Outcome::Done)) if *ended == tool => rows.push(
            row().w_full().px(PAD).py(8.0).child(
                text(done.to_owned())
                    .font(k.ty.text_small)
                    .color(k.c.success.fg)
                    .wrap(),
            ),
        ),
        Some((ended, Outcome::Failed { error, log })) if *ended == tool => {
            let why = text(format!("Couldn't set up {}: {error}", label.to_lowercase()))
                .font(k.ty.text_small)
                .color(k.c.danger.fg)
                .wrap()
                .grow(1.0)
                .min_w(0.0);
            let copy = log.clone().map(|log| {
                Button::new("Copy log")
                    .variant(ButtonVariant::Outline)
                    .on_press_tx(move |_: &mut State, tx: &mut Tx| tx.copy(log.clone()))
                    .build(k)
            });
            rows.push(status_row(why, row().children(copy)));
        }
        _ => {}
    }
    rows
}

fn error_line(k: &Kit, why: String) -> El {
    row()
        .w_full()
        .px(PAD)
        .py(8.0)
        .child(text(why).font(k.ty.text_small).color(k.c.danger.fg).wrap())
}

fn phone(page: &SettingsPage, k: &Kit) -> El {
    let notify = page.settings.as_ref().map_or(Notify::Away, |v| v.notify);
    let notify = wide(
        k,
        "Send notifications",
        SegmentedControl::new(
            &["When I'm away", "Always"],
            Some(usize::from(notify == Notify::Always)),
        )
        .width(Some(CONTROL))
        .on_pick(|s: &mut State, i, _| {
            let notify = if i == 0 { Notify::Away } else { Notify::Always };
            s.change_settings(|v| v.notify = notify);
        })
        .build(k),
    );
    let mut out = col().w_full().gap(12.0);
    match &page.phone.state {
        None => {
            out = out.child(group(k, vec![loading(k)]));
            if let Some(why) = &page.phone.error {
                out = out.child(error_line(k, why.clone()));
            }
        }
        Some(state) => {
            let pairing = state.pairing.as_ref();
            let connection = match &state.link {
                Some(link) => relay_status(link, k),
                None => relay_field(page, pairing.is_none(), k),
            };
            out = out.child(group(k, vec![connection]));
            if let Some(why) = &page.phone.error {
                out = out.child(error_line(k, why.clone()));
            }
            let mut header = row().w_full().center_y().pl(4.0).pt(8.0).gap(6.0).child(
                text("Linked phones")
                    .font(k.ty.text_small_medium)
                    .color(k.c.text_muted),
            );
            if !state.phones.is_empty() {
                header = header
                    .child(
                        text(state.phones.len().to_string())
                            .font(k.ty.text_small)
                            .color(k.c.text_faint),
                    )
                    .child(rune::spacer())
                    .child(
                        Button::new("Link phone")
                            .icon(&icons::PLUS)
                            .variant(ButtonVariant::Ghost)
                            .control_size(ControlSize::Small)
                            .help("Show a QR code to scan with another phone")
                            .disabled(pairing.is_some())
                            .on_press(State::link_phone)
                            .build(k),
                    );
            }
            out = out.child(header);
            if !state.phones.is_empty() {
                let phones = state
                    .phones
                    .iter()
                    .map(|id| linked_phone(k, id, page.phone.confirm_unlink.as_deref() == Some(id)))
                    .collect();
                out = out.child(group(k, phones));
            } else if pairing.is_none() {
                let add = Button::new("Link phone")
                    .icon(&icons::PLUS)
                    .variant(ButtonVariant::Contrast)
                    .help("Show a QR code to scan with your phone")
                    .on_press(State::link_phone)
                    .build(k);
                out = out.child(group(
                    k,
                    vec![compact(
                        k,
                        "No phones linked",
                        Some("Scan a QR code to follow chats from your phone."),
                        add,
                    )],
                ));
            }
            if let Some(pairing) = pairing {
                out = out.child(group(k, vec![pairing_block(page, pairing, k)]));
            }
        }
    }
    out.child(caption(k, "Notifications"))
        .child(group(k, vec![notify]))
}

fn relay_status(link: &RelayLink, k: &Kit) -> El {
    let (color, status, detail) = match link.status {
        LinkStatus::Connected => (k.c.success.icon, "Relay connected", None),
        LinkStatus::Connecting => (k.c.warning.icon, "Relay connecting…", None),
        LinkStatus::Rejected => (
            k.c.danger.icon,
            "Relay rejected this Mac",
            Some("Link a phone again."),
        ),
    };
    let mut info = col().grow(1.0).min_w(0.0).gap(2.0).child(
        row()
            .gap(8.0)
            .center_y()
            .child(dot(color))
            .child(text(status).font(k.ty.ui).color(k.c.text_base).truncate()),
    );
    if let Some(why) = link.error.as_deref().or(detail) {
        info = info.child(
            text(why.to_owned())
                .font(k.ty.text_small)
                .color(k.c.text_muted)
                .wrap(),
        );
    }
    let address = host(&link.relay);
    let trailing = if address.is_empty() {
        el()
    } else {
        text(address.to_owned())
            .font(k.ty.text_small)
            .color(k.c.text_muted)
            .truncate()
    };
    status_row(info, trailing)
}

fn linked_phone(k: &Kit, id: &str, confirm: bool) -> El {
    let name = format!("Phone {}", id.chars().take(8).collect::<String>());
    let label = if confirm {
        format!("Unlink {name}?")
    } else {
        name
    };
    let badge = el()
        .size(28.0, 28.0)
        .radius(7.0)
        .fill(k.c.layer_02)
        .center()
        .child(icon(&icons::PHONE, 14.0).color(k.c.icon_muted))
        .a11y_hidden();
    let info = row()
        .grow(1.0)
        .min_w(0.0)
        .center_y()
        .gap(10.0)
        .child(badge)
        .child(
            text(label)
                .font(k.ty.ui)
                .color(k.c.text_base)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        );
    let phone = id.to_owned();
    let buttons = if confirm {
        row()
            .gap(8.0)
            .child(
                Button::new("Cancel")
                    .variant(ButtonVariant::Outline)
                    .on_press(|s: &mut State| s.confirm_unlink(None))
                    .build(k),
            )
            .child(
                Button::new("Unlink")
                    .variant(ButtonVariant::Danger)
                    .on_press(move |s: &mut State| s.unlink_phone(&phone))
                    .build(k),
            )
    } else {
        row().child(
            Button::new("Unlink")
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut State| s.confirm_unlink(Some(phone.clone())))
                .build(k),
        )
    };
    status_row(info, buttons)
        .key(format!("phone-{id}"))
        .help(id)
}

fn status_row(info: El, buttons: El) -> El {
    row()
        .w_full()
        .px(PAD)
        .py(8.0)
        .min_h(44.0)
        .center_y()
        .gap(12.0)
        .child(info)
        .child(buttons)
}

fn host(relay: &str) -> &str {
    relay.split_once("://").map_or(relay, |(_, host)| host)
}

fn relay_field(page: &SettingsPage, editable: bool, k: &Kit) -> El {
    let input = TextInput::new(&page.phone.relay)
        .label("Relay")
        .placeholder("https://")
        .width(Some(CONTROL))
        .disabled(!editable)
        .on_edit(|s: &mut State| {
            &mut s
                .settings_page_mut()
                .expect("the field is on the settings page")
                .phone
                .relay
        })
        .on_submit(|s: &mut State, _| s.link_phone())
        .build(k);
    wide(k, "Relay", input)
}

fn pairing_block(page: &SettingsPage, pairing: &Pairing, k: &Kit) -> El {
    let cancel = Button::new("Cancel")
        .variant(ButtonVariant::Outline)
        .on_press(State::stop_linking_phone)
        .build(k);
    let body = match pairing {
        Pairing::Waiting { .. } => {
            // White around the code, like paper, so cameras find it in dark mode too.
            let mut tile = el()
                .size(QR_SIZE + 16.0, QR_SIZE + 16.0)
                .radius(10.0)
                .fill(rune::Color::WHITE)
                .center();
            if let Some((_, qr)) = &page.phone.qr {
                tile = tile.child(
                    el().size(QR_SIZE, QR_SIZE)
                        .pixels_fit(qr.pixels(), SurfaceFit::Fill),
                );
            }
            col()
                .items_center()
                .gap(10.0)
                .child(tile)
                .child(
                    text("Scan with your phone's camera")
                        .font(k.ty.ui)
                        .color(k.c.text_base),
                )
                .child(cancel)
        }
        Pairing::Failed { error } => col()
            .items_center()
            .gap(10.0)
            .child(
                text(format!("Couldn't link a phone: {error}"))
                    .font(k.ty.ui)
                    .color(k.c.danger.fg)
                    .wrap(),
            )
            .child(
                row().gap(8.0).child(cancel).child(
                    Button::new("Try again")
                        .variant(ButtonVariant::Neutral)
                        .on_press(State::link_phone)
                        .build(k),
                ),
            ),
        Pairing::Starting | Pairing::Linked => col().items_center().gap(10.0).child(busy(18.0, k)),
    };
    row().w_full().px(PAD).py(16.0).justify_center().child(body)
}

fn about(s: &State, page: &SettingsPage, k: &Kit) -> El {
    col()
        .w_full()
        .gap(12.0)
        .child(about_hero(k))
        .child(caption(k, "Software update"))
        .child(group(k, vec![piron_update(page, k)]))
        .child(caption(k, "pi"))
        .child(group(k, pi_about(s, k)))
        .child(caption(k, "Help"))
        .child(group(k, help(k)))
}

fn about_hero(k: &Kit) -> El {
    let name_font = TextStyle {
        size: 20.0,
        line_height: 26.0,
        ..k.ty.body_medium
    };
    col()
        .w_full()
        .items_center()
        .gap(2.0)
        .pb(4.0)
        .child(icon(&icons::PIRON, 72.0).pb(6.0))
        .child(text("Piron").font(name_font).color(k.c.text_base))
        .child(
            text(format!("Version {}", crate::VERSION))
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .selectable(true),
        )
        .child(
            text("A calm home for your coding agents.")
                .font(k.ty.text_small)
                .color(k.c.text_muted),
        )
}

fn piron_update(page: &SettingsPage, k: &Kit) -> El {
    let (title, hint) = match &page.update {
        Update::Checking => ("Checking for updates…".to_owned(), None),
        Update::Latest => ("Piron is up to date".to_owned(), None),
        Update::Available(version) => (
            format!("Piron {version} is available"),
            Some(Hint::Plain(
                "Updating restarts Piron and stops running chats.".to_owned(),
            )),
        ),
        Update::Installing(version) => (format!("Updating to Piron {version}…"), None),
        Update::Failed { message, .. } => (
            format!("Piron {}", crate::VERSION),
            Some(Hint::Error(message.clone())),
        ),
    };
    let actions = match &page.update {
        Update::Available(version) => {
            let notes = version.clone();
            row()
                .gap(8.0)
                .child(
                    Button::new("Release notes")
                        .variant(ButtonVariant::Outline)
                        .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                            s.open_release_notes(&notes, tx);
                        })
                        .build(k),
                )
                .child(
                    Button::new("Update now")
                        .variant(ButtonVariant::Neutral)
                        .on_press_tx(State::install_update)
                        .build(k),
                )
        }
        Update::Latest | Update::Failed { .. } => row().child(
            Button::new("Check for updates")
                .variant(ButtonVariant::Outline)
                .help("Checks for new versions of Piron and pi.")
                .on_press(State::check_updates)
                .build(k),
        ),
        Update::Checking | Update::Installing(_) => row().child(busy(16.0, k)),
    };
    state_row(k, title, hint, actions)
}

fn pi_about(s: &State, k: &Kit) -> Vec<El> {
    let check_again = || {
        Button::new("Check again")
            .variant(ButtonVariant::Outline)
            .on_press(State::check_pi_info)
            .build(k)
    };
    let install = || {
        Button::new("Install pi")
            .variant(ButtonVariant::Neutral)
            .on_press(State::install_pi)
            .build(k)
    };
    let copy_log = |log: &Option<String>| {
        log.clone().map(|log| {
            Button::new("Copy log")
                .variant(ButtonVariant::Outline)
                .on_press_tx(move |_: &mut State, tx: &mut Tx| tx.copy(log.clone()))
                .build(k)
        })
    };
    match &s.setup.pi {
        PiState::Unknown | PiState::Checking => vec![state_row(
            k,
            "Checking pi…".to_owned(),
            None,
            row().child(busy(16.0, k)),
        )],
        PiState::Installed(info) => {
            let (hint, actions) = match &s.setup.pi_update {
                None => (None, row()),
                Some(Update::Checking) => (
                    Some(Hint::Plain("Checking for updates…".to_owned())),
                    row().child(busy(16.0, k)),
                ),
                Some(Update::Latest) => (Some(Hint::Plain("Up to date".to_owned())), row()),
                Some(Update::Available(version)) => (
                    Some(Hint::Plain(format!("Version {version} is available."))),
                    row().child(
                        Button::new("Update pi")
                            .variant(ButtonVariant::Neutral)
                            .on_press(State::update_pi)
                            .build(k),
                    ),
                ),
                Some(Update::Installing(version)) => (
                    Some(Hint::Plain(format!("Updating to {version}…"))),
                    row().child(busy(16.0, k)),
                ),
                Some(Update::Failed { message, log }) => (
                    Some(Hint::Error(message.clone())),
                    row().gap(8.0).children(copy_log(log)).child(
                        Button::new("Try again")
                            .variant(ButtonVariant::Outline)
                            .on_press(State::check_pi_update)
                            .build(k),
                    ),
                ),
            };
            vec![state_row(k, format!("pi {}", info.version), hint, actions)]
        }
        PiState::Missing => vec![state_row(
            k,
            "pi isn't installed".to_owned(),
            Some(Hint::Plain("Piron needs pi to run agents.".to_owned())),
            row().gap(8.0).child(check_again()).child(install()),
        )],
        PiState::Installing => vec![state_row(
            k,
            "Installing pi…".to_owned(),
            Some(Hint::Plain(
                "Piron also installs Node.js if needed. This may take a minute.".to_owned(),
            )),
            row().child(busy(16.0, k)),
        )],
        PiState::Failed { message, log } => vec![state_row(
            k,
            "pi".to_owned(),
            Some(Hint::Error(message.clone())),
            row()
                .gap(8.0)
                .children(copy_log(log))
                .child(check_again())
                .child(install()),
        )],
    }
}

fn help(k: &Kit) -> Vec<El> {
    vec![
        compact(
            k,
            "Setup guide",
            Some("Install pi, sign in to a provider, and enable agent tools."),
            Button::new("Open setup")
                .variant(ButtonVariant::Outline)
                .on_press(State::open_setup_tour)
                .build(k),
        ),
        compact(
            k,
            "Release notes",
            Some(&format!("See what's new in Piron {}.", crate::VERSION)),
            Button::new("View on GitHub")
                .variant(ButtonVariant::Outline)
                .on_press_tx(|s: &mut State, tx: &mut Tx| {
                    s.open_release_notes(crate::VERSION, tx);
                })
                .build(k),
        ),
        compact(
            k,
            "Report a bug",
            Some("Opens a bug report with your Piron and pi versions filled in."),
            Button::new("Report on GitHub")
                .variant(ButtonVariant::Outline)
                .on_press_tx(State::report_bug)
                .build(k),
        ),
    ]
}

enum Hint {
    Plain(String),
    Error(String),
}

fn state_row(k: &Kit, title: String, hint: Option<Hint>, actions: El) -> El {
    let hint = hint.map(|hint| {
        let (line, color) = match hint {
            Hint::Plain(line) => (line, k.c.text_muted),
            Hint::Error(line) => (line, k.c.danger.fg),
        };
        text(line).font(k.ty.text_small).color(color).wrap()
    });
    status_row(
        col()
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .child(text(title).font(k.ty.ui_medium).color(k.c.text_base))
            .children(hint),
        actions.center_y(),
    )
}

fn group_by<'a, T>(
    items: impl IntoIterator<Item = &'a T>,
    key: impl Fn(&'a T) -> &'a str,
) -> Vec<(&'a str, Vec<&'a T>)> {
    let mut groups: Vec<(&'a str, Vec<&'a T>)> = Vec::new();
    for item in items {
        let name = key(item);
        if let Some((_, list)) = groups.iter_mut().find(|(existing, _)| *existing == name) {
            list.push(item);
        } else {
            groups.push((name, vec![item]));
        }
    }
    groups
}

fn divided(k: &Kit, rows: Vec<El>) -> El {
    let mut list = col().w_full();
    for (i, line) in rows.into_iter().enumerate() {
        if i > 0 {
            list = list.child(el().w_full().h(1.0).fill(k.c.border_muted));
        }
        list = list.child(line);
    }
    list
}

/// A card's label above a list of rows, with how many of them are on.
fn list_label(k: &Kit, title: &str, detail: Option<String>) -> El {
    row()
        .w_full()
        .px(PAD)
        .py(8.0)
        .center_y()
        .gap(8.0)
        // Smaller and muted, so the label reads as one above the rows, not as one of them.
        .child(
            text(title.to_owned())
                .font(k.ty.text_small_medium)
                .color(k.c.text_muted)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
        .children(detail.map(|d| text(d).font(k.ty.text_small).color(k.c.text_muted)))
}

fn group(k: &Kit, rows: Vec<El>) -> El {
    divided(k, rows)
        .radius(k.radius.lg)
        .fill(k.c.layer_01)
        .border(1.0, k.c.border_muted)
}

fn wide(k: &Kit, label: &str, control: El) -> El {
    row()
        .w_full()
        .px(PAD)
        .py(8.0)
        .min_h(44.0)
        .center_y()
        .gap(12.0)
        .child(
            text(label.to_owned())
                .font(k.ty.ui)
                .color(k.c.text_base)
                .wrap()
                .w(LABEL)
                // A larger text size narrows the card, so the label wraps rather than push
                // the control out of it.
                .min_w(0.0)
                .shrink(),
        )
        .child(row().grow(1.0).justify_end().child(control))
}

fn with_hint(line: El, k: &Kit, hint: &str) -> El {
    col().w_full().child(line).child(
        text(hint.to_owned())
            .font(k.ty.text_small)
            .color(k.c.text_muted)
            .wrap()
            .px(PAD)
            .pb(10.0),
    )
}

fn compact(k: &Kit, label: &str, hint: Option<&str>, control: El) -> El {
    let hint = hint.map(|h| {
        text(h.to_owned())
            .font(k.ty.text_small)
            .color(k.c.text_muted)
            .wrap()
    });
    row()
        .w_full()
        .px(PAD)
        .py(8.0)
        .min_h(44.0)
        .center_y()
        .gap(12.0)
        .child(
            col()
                .grow(1.0)
                .gap(2.0)
                .child(
                    text(label.to_owned())
                        .font(k.ty.ui)
                        .color(k.c.text_base)
                        .wrap(),
                )
                .children(hint),
        )
        .child(control)
}
