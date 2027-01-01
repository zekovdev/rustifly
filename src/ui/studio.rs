//! Listening journal and local controls for music, layout and output.
use super::widgets;
use crate::{
    app::App,
    i18n::Locale,
    model::Action,
    studio::{Artwork, Command, Rule},
    theme,
};
use egui::{Context, Id, Ui};
use std::collections::{BTreeMap, HashSet};

pub(super) mod inspector;

fn key() -> Id {
    Id::unique("rustifly-studio-tab")
}
pub(crate) fn open(ctx: &Context, tab: usize) {
    ctx.data_mut(|d| d.insert_temp(key(), tab));
    ctx.request_repaint();
}
pub(super) fn is_open(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<usize>(key()).is_some())
}
fn selection(ui: &Ui, name: &str) -> usize {
    ui.ctx()
        .data(|d| d.get_temp::<usize>(key().with(name)))
        .unwrap_or(0)
}
fn select(ui: &Ui, name: &str, i: usize) {
    ui.ctx().data_mut(|d| d.insert_temp(key().with(name), i));
}
fn label(de: bool) -> impl Fn(&'static str, &'static str) -> &'static str {
    move |a, b| if de { a } else { b }
}
pub(super) fn show(app: &mut App, ctx: &Context) {
    if app.studio_session.lyric_window {
        super::lyrics::companion_window(app, ctx);
    }
    if app.studio_session.mini {
        mini(app, ctx);
    }
    let Some(mut tab) = ctx.data(|d| d.get_temp::<usize>(key())) else {
        return;
    };
    let mut visible = true;
    let p = app.palette;
    let t = label(app.locale == Locale::German);
    let bounds = ctx.content_rect().size();
    let w = 560f32.min(bounds.x - 76.);
    egui::Window::new("Rustifly Studio")
        .id(key().with("window"))
        .title_bar(false)
        .frame(
            theme::popover_frame(p.overlay, p.outline, p.text)
                .inner_margin(18)
                .corner_radius(22),
        )
        .collapsible(false)
        .default_width(w)
        .default_height((bounds.y - 150.).min(480.))
        .min_width(330.)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            ui.set_width(w);
            ui.horizontal(|ui| {
                theme::icon(ui, theme::Icon::AudioLines, 22.0, p.accent);
                theme::text(ui, "Rustifly Studio", theme::bold(21.0), p.text);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme::icon_button(
                        ui,
                        theme::Icon::X,
                        17.0,
                        p.secondary,
                        p.text,
                        t("Schließen", "Close"),
                    )
                    .clicked()
                    {
                        visible = false;
                    }
                });
            });
            ui.add_space(12.0);
            if let Some(i) = widgets::chips(
                ui,
                &p,
                &[
                    (0, t("Rückblick", "Recap")),
                    (1, "DJ"),
                    (2, t("Mixregeln", "Smart mixes")),
                    (3, "Layout"),
                    (4, "Player"),
                ],
                tab,
            ) {
                tab = i;
                open(ctx, i);
            }
            ui.add_space(12.);
            egui::ScrollArea::vertical()
                .id_salt(("studio-pane", tab))
                .max_height((bounds.y - 210.).clamp(170., 465.))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_min_width(w - 22.);
                    ui.spacing_mut().item_spacing.y = 9.;
                    ui.push_id(tab, |ui| {
                        let changed = match tab {
                            0 => recap(app, ui),
                            1 => dj(app, ui),
                            2 => rules(app, ui),
                            3 => layout(app, ui),
                            _ => player(app, ui),
                        };
                        if changed {
                            app.note_session_change();
                        }
                    });
                });
        });
    if !visible || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        ctx.data_mut(|d| d.remove::<usize>(key()));
    }
}
fn recap(app: &mut App, ui: &mut Ui) -> bool {
    let t = label(app.locale == Locale::German);
    let p = app.palette;
    let now = jiff::ZonedDateTime::now();
    // Keep only calendar labels in the egui cache, never account data.
    let date = now.date();
    let calendar = key().with("calendar");
    let calendar_labels = ui.data_mut(|d| {
        type Labels = std::sync::Arc<(String, String, [String; 28])>;
        let cached = d.get_temp::<(jiff::civil::Date, Labels)>(calendar);
        if let Some((at, labels)) = cached
            && at == date
        {
            return labels;
        }
        let labels = std::sync::Arc::new((
            date.to_string(),
            now.strftime("%G-%V").to_string(),
            std::array::from_fn(|i| {
                date.checked_sub(jiff::Span::new().days((27 - i) as i32))
                    .unwrap_or(date)
                    .to_string()
            }),
        ));
        d.insert_temp(calendar, (date, labels.clone()));
        labels
    });
    let (day, week, days) = calendar_labels.as_ref();

    let mut period = selection(ui, "period");
    if let Some(i) = widgets::chips(
        ui,
        &p,
        &[
            (0, t("Heute", "Today")),
            (1, t("Woche", "Week")),
            (2, t("Monat", "Month")),
            (3, t("Jahr", "Year")),
        ],
        period,
    ) {
        period = i;
        select(ui, "period", i);
    }
    if period == 3 {
        theme::text(
            ui,
            format!("Rustifly Wrapped  {}", &day[..4]),
            theme::bold(19.),
            p.text,
        );
        let mut count = 0usize;
        let mut artists = HashSet::new();
        let mut plays = 0u64;
        for song in app
            .studio
            .songs
            .values()
            .filter(|s| s.last.starts_with(&day[..4]) && s.plays > 0)
        {
            count += 1;
            plays += u64::from(song.plays);
            artists.insert(&song.artist);
        }
        theme::text(
            ui,
            format!(
                "{count} {}    {} {}    {plays} {}",
                t("Titel", "tracks"),
                artists.len(),
                t("Künstler", "artists"),
                t("Wiedergaben", "plays")
            ),
            theme::medium(14.),
            p.secondary,
        );
    }
    let matches = |date: &str, d: &crate::studio::Day| match period {
        0 => date == day,
        1 => d.week == *week,
        2 => date.starts_with(&day[..7]),
        _ => date.starts_with(&day[..4]),
    };
    let ms = app
        .studio
        .days
        .iter()
        .filter(|(k, d)| matches(k, d))
        .map(|(_, d)| d.ms)
        .fold(0_u64, u64::saturating_add);
    theme::text(
        ui,
        format!(
            "{} h  {:02} min  {:02} s",
            ms / 3600000,
            ms / 60000 % 60,
            ms / 1000 % 60
        ),
        theme::bold(30.),
        p.text,
    );
    theme::text(
        ui,
        t("Letzte 28 Tage", "Last 28 days"),
        theme::medium(13.),
        p.secondary,
    );
    let data = days
        .each_ref()
        .map(|day| app.studio.days.get(day).map_or(0, |d| d.ms));
    let scale = *data.iter().max().unwrap_or(&0) as f32;
    let k = crate::motion::entrance(ui.ctx(), key().with("recap"), 0.42);
    let (r, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width() - 4., 76.),
        egui::Sense::hover(),
    );
    let pitch = r.width() / 28.;
    for (i, &ms) in data.iter().enumerate() {
        let height = 3. + k * ms as f32 / scale.max(1.) * 69.;
        let rect = egui::Rect::from_min_size(
            egui::pos2(r.left() + pitch * i as f32, r.bottom() - height),
            egui::vec2(pitch - 4., height),
        );
        ui.painter().rect_filled(
            rect,
            3.,
            if ms > 0 {
                p.accent
            } else {
                p.secondary.gamma_multiply(0.35)
            },
        );
        ui.interact(rect, key().with(("day", i)), egui::Sense::hover())
            .on_hover_ui(|ui| {
                ui.label(format!("{} · {} min", days[i], ms / 60000));
            });
    }
    let changed = ui
        .checkbox(
            &mut app.studio.private,
            t(
                "Hörstatistik und Mixarchiv pausieren",
                "Pause stats and mix archive",
            ),
        )
        .changed();
    ui.separator();
    let mut view = selection(ui, "rank");
    if let Some(i) = widgets::chips(
        ui,
        &p,
        &[
            (0, "Top 100"),
            (1, t("Übersprungen", "Skipped")),
            (2, t("Neue Künstler", "New artists")),
            (3, t("Verlauf", "History")),
        ],
        view,
    ) {
        view = i;
        select(ui, "rank", i);
    }
    let id = key().with("history-query");
    let mut query = ui
        .data_mut(|d| d.remove_temp::<String>(id))
        .unwrap_or_default();
    if ui
        .add(
            egui::TextEdit::singleline(&mut query)
                .char_limit(96)
                .desired_width(ui.available_width() - 16.)
                .hint_text(t("Hörverlauf durchsuchen", "Search listening history")),
        )
        .changed()
    {
        select(ui, "events", 0);
    }
    let needle = search_text(query.trim());
    ui.data_mut(|d| d.insert_temp(id, query));
    if view == 3 && !app.studio.timeline.is_empty() {
        let mut page = selection(ui, "events");
        let matches = app
            .studio
            .timeline
            .iter()
            .filter_map(|(uri, stamp, skipped)| {
                let s = app.studio.songs.get(uri)?;
                (needle.is_empty()
                    || words_match(
                        &needle,
                        &search_text(&format!("{} {} {}", s.title, s.artist, stamp)),
                    )
                    .is_some())
                .then_some((uri, stamp, *skipped, s))
            })
            .collect::<Vec<_>>();
        let last = matches.len().saturating_sub(1) / 25;
        page = page.min(last);
        if last > 0 {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled_ui(page > 0, |ui| {
                        theme::soft_button(ui, &p, None, t("Neuer", "Newer"), false)
                    })
                    .inner
                    .clicked()
                {
                    page = page.saturating_sub(1);
                }
                ui.label(format!("{} / {}", page + 1, last + 1));
                if ui
                    .add_enabled_ui(page < last, |ui| {
                        theme::soft_button(ui, &p, None, t("Älter", "Older"), false)
                    })
                    .inner
                    .clicked()
                {
                    page += 1;
                }
            });
        }
        select(ui, "events", page);
        if matches.is_empty() {
            ui.label(t("Keine Treffer", "No matches"));
        }
        for (uri, stamp, skip, s) in matches.into_iter().skip(page * 25).take(25) {
            let tag = if skip {
                t("  ·  Übersprungen", "  ·  Skipped")
            } else {
                ""
            };
            if theme::choice(
                ui,
                false,
                format!("{stamp}   {}  ·  {}{tag}", s.title, s.artist),
            )
            .clicked()
            {
                app.actions.push(Action::PlayUris {
                    uris: vec![uri.clone()],
                    index: 0,
                });
            }
        }
        return changed;
    }
    let mut songs: Vec<_> = app
        .studio
        .songs
        .iter()
        .filter(|(_, s)| {
            (needle.is_empty()
                || words_match(&needle, &search_text(&format!("{} {}", s.title, s.artist)))
                    .is_some())
                && s.last.starts_with(&day[..4])
                && if view == 1 { s.skips > 0 } else { s.plays > 0 }
        })
        .collect();
    if view == 2 {
        let mut first = BTreeMap::new();
        for s in app.studio.songs.values() {
            first
                .entry(&s.artist)
                .and_modify(|f: &mut &String| *f = (*f).min(&s.first))
                .or_insert(&s.first);
        }
        songs.sort_unstable_by_key(|(_, s)| std::cmp::Reverse(&s.first));
        let mut seen = HashSet::new();
        songs.retain(|(_, s)| first[&s.artist].starts_with(&day[..4]) && seen.insert(&s.artist));
    } else if view == 3 {
        songs.sort_unstable_by_key(|(_, s)| std::cmp::Reverse(&s.last));
    } else {
        songs.sort_unstable_by_key(|(_, s)| {
            std::cmp::Reverse((if view == 1 { s.skips } else { s.plays }, s.ms))
        });
    }
    if songs.is_empty() {
        ui.label(t("Noch keine Einträge", "No entries yet"));
    }
    for (i, (uri, s)) in songs.iter().take(100).enumerate() {
        let name = if view == 3 {
            format!("{}   {}  ·  {}", s.last, s.title, s.artist)
        } else if view == 2 {
            format!("{}  ·  {}", i + 1, s.artist)
        } else {
            format!(
                "{}   {}  ·  {}   ×{}",
                i + 1,
                s.title,
                s.artist,
                if view == 1 { s.skips } else { s.plays }
            )
        };
        if crate::theme::choice(ui, false, name).clicked() {
            app.actions.push(Action::PlayUris {
                uris: vec![(*uri).clone()],
                index: 0,
            });
        }
    }
    changed
}
fn dj(app: &mut App, ui: &mut Ui) -> bool {
    let t = label(app.locale == Locale::German);
    let p = app.palette;
    let mut dirty = false;
    if let Some(n) = app.now_playing()
        && n.uri.starts_with("spotify:track:")
    {
        theme::text(ui, n.title, theme::bold(20.), p.text);
        ui.horizontal_wrapped(|ui| {
            for (name, points) in [
                (t("Mehr davon", "More like this"), 3),
                (t("Weniger", "Less like this"), -2),
                (t("Nie im DJ", "Never in DJ"), -5),
            ] {
                if theme::pill_button(ui, &p, name, false).clicked() {
                    app.actions.push(Action::Studio(Command::Feedback(points)));
                }
            }
        });
    }
    let profile = &mut app.dj_profile;
    if !profile.today.is_empty() {
        profile.check_day();
        dirty |= profile.today.is_empty();
    }
    dirty |= ui
        .checkbox(
            &mut profile.random,
            t(
                "Zufall ohne Geschmacksprofil",
                "Shuffle without taste ranking",
            ),
        )
        .changed();
    ui.add_enabled_ui(!profile.random, |ui| {
        dirty |= ui
            .checkbox(
                &mut profile.daypart,
                t(
                    "Automatik nach Uhrzeit und Wochentag",
                    "Automatic by time and weekday",
                ),
            )
            .changed();
        if let Some(flow) = widgets::chips(
            ui,
            &p,
            &[
                (0, t("Freier Verlauf", "Free flow")),
                (1, t("Energie aufbauen", "Build up")),
                (-1, t("Ausklang", "Wind down")),
            ],
            profile.flow,
        ) {
            profile.flow = flow;
            dirty = true;
        }
    });
    for (name, list) in [
        (t("Heute ausgelassen", "Skipped today"), &mut profile.today),
        (
            t("Gesperrte Künstler", "Blocked artists"),
            &mut profile.blocked_artists,
        ),
    ] {
        if !list.is_empty() {
            ui.collapsing(format!("{name} · {}", list.len()), |ui| {
                list.retain(|key, value| {
                    let remove = ui
                        .push_id(key, |ui| {
                            theme::choice(ui, false, format!("{value}  ×")).clicked()
                        })
                        .inner;
                    dirty |= remove;
                    !remove
                });
            });
        }
    }
    if !profile.banned.is_empty() {
        ui.collapsing(
            format!("{} · {}", t("Gesperrt", "Blocked"), profile.banned.len()),
            |ui| {
                profile.banned.retain(|uri, title| {
                    if theme::choice(ui, false, format!("{}  ×", title)).clicked() {
                        profile.skipped.retain(|u| u != uri);
                        dirty = true;
                        false
                    } else {
                        true
                    }
                });
            },
        );
    }
    if theme::pill_button(ui, &p, t("Neuer Mix", "New mix"), true).clicked() {
        app.actions
            .push(Action::SteerDj(crate::mix::Direction::Auto));
    }
    ui.separator();
    theme::text(ui, t("Mixarchiv", "Mix archive"), theme::bold(18.), p.text);
    if app.studio.mixes.is_empty() {
        ui.label(t("Noch keine Mixe", "No mixes yet"));
    }
    for starred in [true, false] {
        for (i, set) in app
            .studio
            .mixes
            .iter_mut()
            .enumerate()
            .filter(|(_, s)| s.starred == starred)
        {
            ui.push_id(i, |ui| {
                ui.horizontal(|ui| {
                    dirty |= ui
                        .toggle_value(&mut set.starred, t("Favorit", "Favorite"))
                        .changed();
                    if theme::soft_button(ui, &p, None, t("Abspielen", "Play"), false).clicked() {
                        app.actions.push(Action::PlayUris {
                            uris: set.uris.clone(),
                            index: 0,
                        });
                    }
                    ui.label(format!("{}   ·   {}", set.date, set.uris.len()));
                });
                ui.collapsing(set.names.first().map_or("Mix", String::as_str), |ui| {
                    for (j, name) in set.names.iter().enumerate() {
                        if crate::theme::choice(ui, false, name).clicked() {
                            app.actions.push(Action::PlayUris {
                                uris: set.uris.clone(),
                                index: j as u32,
                            });
                        }
                    }
                });
            });
        }
    }
    dirty
}

#[derive(Clone, Default)]
struct RuleResults {
    rule: Rule,
    revision: u64,
    listens: u64,
    artist_genres: u64,
    explicit: bool,
    len: usize,
    indices: Vec<usize>,
}

fn rules(app: &mut App, ui: &mut Ui) -> bool {
    let t = label(app.locale == Locale::German);
    let p = app.palette;
    let mut dirty = false;
    let rules = &mut app.studio.rules;
    let mut i = selection(ui, "rules").min(rules.len().saturating_sub(1));
    ui.horizontal_wrapped(|ui| {
        for (j, rule) in rules.iter().enumerate() {
            let name = if rule.label.is_empty() {
                format!("Mix {}", j + 1)
            } else {
                rule.label.clone()
            };
            if crate::theme::choice(ui, j == i, name).clicked() {
                i = j;
                select(ui, "rules", j);
            }
        }
        if theme::pill_button(ui, &p, t("+ Neuer Mix", "+ New mix"), false).clicked() {
            i = rules.len();
            rules.push(Rule::default());
            select(ui, "rules", i);
            dirty = true;
        }
    });
    let Some(rule) = rules.get_mut(i) else {
        return dirty;
    };
    ui.horizontal(|ui| {
        dirty |= ui
            .add(
                egui::TextEdit::singleline(&mut rule.label)
                    .hint_text("Name")
                    .desired_width(140.)
                    .char_limit(48),
            )
            .changed();
        dirty |= ui
            .add(
                egui::TextEdit::singleline(&mut rule.text)
                    .hint_text(t("Titel, Künstler, Album", "Track, artist, album"))
                    .desired_width(220.)
                    .char_limit(100),
            )
            .changed();
    });
    ui.horizontal_wrapped(|ui| {
        dirty |= ui
            .checkbox(&mut rule.unplayed, t("Ungehört", "Unplayed"))
            .changed();
        dirty |= ui.checkbox(&mut rule.clean, "Clean").changed();
        if ui
            .checkbox(&mut rule.duplicates, t("Nur Duplikate", "Duplicates only"))
            .changed()
        {
            rule.versions = false;
            dirty = true;
        }
        if ui
            .checkbox(&mut rule.versions, t("Andere Versionen", "Other versions"))
            .changed()
        {
            rule.duplicates = false;
            dirty = true;
        }
    });
    dirty |= ui
        .add(
            egui::Slider::new(&mut rule.popularity, 0..=100)
                .text(t("Max. Popularität", "Max. popularity")),
        )
        .changed();
    dirty |= ui
        .add(
            egui::Slider::new(&mut rule.max_minutes, 0..=20)
                .text(t("Max. Minuten · 0 für alle", "Max. minutes · 0 for all")),
        )
        .changed();
    ui.horizontal_wrapped(|ui| {
        ui.label(t("Ab Jahr · 0 für alle", "From year · 0 for all"));
        dirty |= ui
            .add(egui::DragValue::new(&mut rule.after).range(0..=2100))
            .changed();
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(t("Mind. Wiedergaben", "Minimum plays"));
        dirty |= ui
            .add(egui::DragValue::new(&mut rule.min_plays).range(0..=65535))
            .changed();
        dirty |= ui
            .add(
                egui::TextEdit::singleline(&mut rule.genre)
                    .hint_text(t("Genre der Top-Künstler", "Top artist genre"))
                    .desired_width(176.)
                    .char_limit(48),
            )
            .changed();
    });
    use crate::mix::Mood;
    ui.horizontal_wrapped(|ui| {
        for (mood, name) in [
            (Mood::Auto, t("Alle", "All")),
            (Mood::Chill, "Chill"),
            (Mood::Party, "Party"),
            (Mood::Gaming, "Gaming"),
            (Mood::Training, t("Training", "Workout")),
            (Mood::Focus, t("Fokus", "Focus")),
            (Mood::Drive, "Drive"),
        ] {
            if theme::soft_button(ui, &p, None, name, rule.mood == mood).clicked() {
                rule.mood = mood;
                dirty = true;
            }
        }
    });
    let artists = app.home.top_artists.get().map_or(&[][..], Vec::as_slice);
    let artist_genres = if rule.genre.trim().is_empty() && rule.mood == Mood::Auto {
        0
    } else {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for a in artists {
            a.name.hash(&mut h);
            a.genres.hash(&mut h);
        }
        h.finish()
    };
    let list = &app.library.liked;
    let id = key().with("rule-results");
    let mut hits = ui
        .ctx()
        .data_mut(|d| d.remove_temp::<RuleResults>(id))
        .unwrap_or_default();
    let listens = if rule.unplayed || rule.min_plays > 0 {
        app.studio_session.plays_revision
    } else {
        0
    };
    if hits.rule != *rule
        || hits.revision != list.revision
        || hits.len != list.items.len()
        || hits.explicit != app.settings.allow_explicit
        || hits.artist_genres != artist_genres
        || hits.listens != listens
    {
        let query = rule.text.trim().to_lowercase();
        let genre = rule.genre.trim().to_lowercase();
        let genres: HashSet<_> = artists
            .iter()
            .filter(|a| {
                !genre.is_empty() && a.genres.iter().any(|g| g.to_lowercase().contains(&genre))
            })
            .map(|a| a.name.as_str())
            .collect();
        let mood: HashSet<_> = artists
            .iter()
            .filter(|a| rule.mood != Mood::Auto && a.genres.iter().any(|g| rule.mood.matches(g)))
            .map(|a| a.name.as_str())
            .collect();
        let mut seen = HashSet::new();
        let mut indices: Vec<_> = (0..list.items.len())
            .filter(|&idx| {
                let s = &list.items[idx].track;
                !s.uri.is_empty()
                    && (app.settings.allow_explicit || !s.explicit)
                    && (rule.min_plays == 0
                        || app
                            .studio
                            .songs
                            .get(&s.uri)
                            .is_some_and(|entry| entry.plays >= u32::from(rule.min_plays)))
                    && (genre.is_empty()
                        || s.artists.iter().any(|a| genres.contains(a.name.as_str())))
                    && (rule.mood == Mood::Auto
                        || rule.mood.matches(&s.name)
                        || s.album.as_ref().is_some_and(|a| rule.mood.matches(&a.name))
                        || s.artists.iter().any(|a| mood.contains(a.name.as_str())))
                    && rule.accepts(
                        s,
                        rule.unplayed && app.studio.songs.get(&s.uri).is_some_and(|s| s.plays > 0),
                        &query,
                    )
                    && (rule.versions || seen.insert(crate::studio::identity(s)) != rule.duplicates)
            })
            .collect();
        if rule.versions {
            indices = crate::studio::version_rows(
                indices
                    .into_iter()
                    .map(|idx| (idx, list.items[idx].track.as_ref())),
            );
        }
        indices.sort_by_cached_key(|&idx| list.items[idx].track.name.to_lowercase());
        hits = RuleResults {
            rule: rule.clone(),
            revision: list.revision,
            len: list.items.len(),
            explicit: app.settings.allow_explicit,
            listens,
            artist_genres,
            indices,
        };
        select(ui, "jump", 0);
    }
    let results = &hits.indices;
    ui.horizontal_wrapped(|ui| {
        if !results.is_empty()
            && theme::pill_button(
                ui,
                &p,
                &format!("{} · {}", t("Abspielen", "Play"), results.len()),
                true,
            )
            .clicked()
        {
            app.actions.push(Action::PlayUris {
                uris: results
                    .iter()
                    .map(|&idx| list.items[idx].track.uri.clone())
                    .collect(),
                index: 0,
            });
        }
        if theme::soft_button(ui, &p, None, t("Regel löschen", "Delete rule"), false).clicked() {
            rules.remove(i);
            dirty = true;
        }
    });
    if results.is_empty() {
        ui.label(t(
            "Keine passenden Lieblingssongs",
            "No matching liked songs",
        ));
    }
    let mut at = selection(ui, "jump").min(results.len().saturating_sub(1));
    if results.len() > 50 {
        ui.horizontal_wrapped(|ui| {
            for c in 'A'..='Z' {
                if crate::theme::choice(ui, false, c.to_string()).clicked() {
                    at = results
                        .iter()
                        .position(|&idx| {
                            list.items[idx]
                                .track
                                .name
                                .to_ascii_uppercase()
                                .starts_with(c)
                        })
                        .unwrap_or(0);
                    select(ui, "jump", at);
                }
            }
        });
    } else {
        at = 0;
    }
    if results.len() > 50 {
        ui.horizontal(|ui| {
            if theme::step_button(
                ui,
                &p,
                theme::Icon::ChevronLeft,
                at > 0,
                t("Zurück", "Back"),
            )
            .clicked()
            {
                at = at.saturating_sub(50);
                select(ui, "jump", at);
            }
            ui.label(format!(
                "{}–{} / {}",
                at + 1,
                (at + 50).min(results.len()),
                results.len()
            ));
            if theme::step_button(
                ui,
                &p,
                theme::Icon::ChevronRight,
                at + 50 < results.len(),
                t("Weiter", "Next"),
            )
            .clicked()
            {
                at += 50;
                select(ui, "jump", at);
            }
        });
    }
    for &idx in results.iter().skip(at).take(50) {
        let s = &list.items[idx].track;
        if crate::theme::choice(
            ui,
            false,
            format!(
                "{}  ·  {}",
                s.name,
                s.artists.first().map_or("", |a| &a.name)
            ),
        )
        .clicked()
        {
            app.actions.push(Action::PlayUris {
                uris: vec![s.uri.clone()],
                index: 0,
            });
        }
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, hits));
    dirty
}
pub(super) fn home_view(app: &mut App, ui: &mut Ui) -> bool {
    use crate::studio::HomeView;
    let t = label(app.locale == Locale::German);
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        for (view, name) in [
            (HomeView::Quick, t("Schnellzugriff", "Quick access")),
            (HomeView::Focus, t("Fokus", "Focus")),
            (HomeView::Compact, t("Kompakt", "Compact")),
        ] {
            if theme::tab_button(ui, None, name, app.studio.home_view == view).clicked() {
                app.studio.home_view = view;
                changed = true;
            }
        }
    });
    changed
}

fn layout(app: &mut App, ui: &mut Ui) -> bool {
    let t = label(app.locale == Locale::German);
    let mut dirty = false;
    let p = app.palette;
    theme::text(ui, t("Startseite", "Home"), theme::bold(18.), p.text);
    dirty |= home_view(app, ui);
    ui.horizontal_wrapped(|ui| {
        let mut slot = selection(ui, "home-layout").min(2);
        for i in 0..3 {
            if ui
                .selectable_label(slot == i, format!("{} {}", t("Profil", "Profile"), i + 1))
                .clicked()
            {
                slot = i;
                select(ui, "home-layout", i);
            }
        }
        let exists = app.studio.layouts.contains_key(&(slot as u8));
        if ui
            .add_enabled(exists, egui::Button::new(t("Laden", "Load")))
            .clicked()
        {
            dirty |= app.studio.restore_layout(slot as u8);
        }
        if ui
            .button(if exists {
                t("Überschreiben", "Overwrite")
            } else {
                t("Speichern", "Save")
            })
            .clicked()
        {
            app.studio.save_layout(slot as u8);
            dirty = true;
        }
    });
    let order = app.studio.order();
    let labels = [
        t("Schnellzugriff", "Quick access"),
        t("Für dich", "Made for you"),
        t("Neuheiten", "Releases"),
        t("Zuletzt gehört", "Recent"),
        "Podcasts",
        t("Top-Künstler", "Top artists"),
        "Top-Songs",
        t("Empfehlungen", "Recommendations"),
    ];
    let mut swap = None;
    for (i, id) in order.iter().copied().enumerate() {
        let row = ui
            .horizontal(|ui| {
                ui.dnd_drag_source(key().with(("shelf", id)), i, |ui| {
                    ui.label("≡");
                });
                if theme::step_button(
                    ui,
                    &p,
                    theme::Icon::ChevronUp,
                    i > 0,
                    t("Nach oben", "Move up"),
                )
                .clicked()
                {
                    swap = Some((i, i - 1));
                }
                if theme::step_button(
                    ui,
                    &p,
                    theme::Icon::ChevronDown,
                    i < 7,
                    t("Nach unten", "Move down"),
                )
                .clicked()
                {
                    swap = Some((i, i + 1));
                }
                let mut shown = !app.studio.hidden.contains(&id);
                if ui.checkbox(&mut shown, labels[id as usize]).changed() {
                    if shown {
                        app.studio.hidden.retain(|&j| j != id);
                    } else {
                        app.studio.hidden.push(id);
                    }
                    dirty = true;
                }
            })
            .response;
        if let Some(from) = row.dnd_release_payload::<usize>()
            && *from < 8
        {
            swap = Some((*from, i));
        }
    }
    if let Some((from, to)) = swap {
        let mut new = order.to_vec();
        let id = new.remove(from);
        new.insert(to, id);
        app.studio.shelves = new;
        dirty = true;
    }
    if ui
        .button(t("Anordnung zurücksetzen", "Reset layout"))
        .clicked()
    {
        app.studio.shelves.clear();
        app.studio.hidden.clear();
        dirty = true;
    }
    ui.separator();
    theme::text(
        ui,
        t("Playlist-Cover", "Playlist artwork"),
        theme::bold(18.),
        p.text,
    );
    if let Some(lists) = app.library.playlists.get()
        && !lists.is_empty()
    {
        let mut i = selection(ui, "art").min(lists.len() - 1);
        egui::ComboBox::from_id_salt("art-list")
            .selected_text(&lists[i].name)
            .popup_style(crate::theme::dropdown())
            .show_ui(ui, |ui| {
                for (j, list) in lists.iter().enumerate() {
                    if theme::choice(ui, i == j, &list.name).clicked() {
                        i = j;
                        select(ui, "art", j);
                    }
                }
            });
        let list = &lists[i];
        let mut remove = false;
        if let Some(art) = app.studio.covers.get_mut(&list.id) {
            ui.horizontal_wrapped(|ui| {
                let (r, _) = ui.allocate_exact_size(egui::Vec2::splat(48.), egui::Sense::hover());
                cover(ui, r, art);
                dirty |= ui
                    .add(
                        egui::TextEdit::singleline(&mut art.letters)
                            .desired_width(65.)
                            .char_limit(3),
                    )
                    .changed();
                dirty |= ui
                    .add(
                        egui::Slider::new(&mut art.hue, 0..=255)
                            .show_value(false)
                            .text(t("Farbe", "Color")),
                    )
                    .changed();
                remove = theme::soft_button(ui, &p, None, "Original", false).clicked();
            });
        } else if ui
            .button(t("Eigenes Cover gestalten", "Create custom cover"))
            .clicked()
        {
            app.studio.covers.insert(
                list.id.clone(),
                Artwork {
                    hue: 140,
                    letters: list.name.chars().take(2).collect(),
                },
            );
            dirty = true;
        }
        if remove {
            app.studio.covers.remove(&list.id);
            dirty = true;
        }
    }
    dirty
}
pub(super) fn cover(ui: &Ui, r: egui::Rect, art: &Artwork) {
    let color = egui::ecolor::Hsva::new(f32::from(art.hue) / 255., 0.78, 0.68, 1.);
    ui.painter().rect_filled(r, 6., egui::Color32::from(color));
    ui.painter().text(
        r.center(),
        egui::Align2::CENTER_CENTER,
        &art.letters,
        theme::bold(r.width() * 0.32),
        egui::Color32::WHITE,
    );
}
fn mini(app: &mut App, ctx: &Context) {
    use crate::theme::Icon;
    let now = app.now_playing();
    let p = app.palette;
    let de = app.locale == Locale::German;
    let opacity = if app.studio.mini_opacity == 0 {
        94
    } else {
        app.studio.mini_opacity.clamp(50, 100)
    };
    let surface = p
        .panel
        .lerp_to_gamma(app.now_playing_tint().unwrap_or(p.panel), 0.19);
    let fill = surface.gamma_multiply(f32::from(opacity) / 100.);
    let id = egui::ViewportId::from_hash_of("rustifly-mini");
    let plain = app.studio.mini_plain;
    let size = [if plain { 360. } else { 428. }, 80.];
    ctx.show_viewport_immediate(
        id,
        egui::ViewportBuilder::default()
            .with_title("Rustifly Mini")
            .with_transparent(true)
            .with_decorations(false)
            .with_window_level(if app.studio.mini_unpinned {
                egui::WindowLevel::Normal
            } else {
                egui::WindowLevel::AlwaysOnTop
            })
            .with_resizable(false)
            .with_inner_size(size),
        |ui, _| {
            if ui.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape)) {
                app.studio_session.mini = false;
            }
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::new()
                        .fill(fill)
                        .stroke(egui::Stroke::new(1.0, p.outline))
                        .corner_radius(17.)
                        .inner_margin(10.),
                )
                .show(ui, |ui| {
                    let r = ui.max_rect();
                    let x = r.left() + if plain { 0. } else { 68. };
                    if !plain {
                        widgets::playing_cover(
                            ui,
                            &p,
                            app.backend.art(),
                            "studio-mini",
                            now.as_ref()
                                .and_then(|n| n.art_small.as_deref().or(n.art_url.as_deref())),
                            egui::Rect::from_min_size(r.min, egui::Vec2::splat(60.)),
                            10.,
                        );
                    }
                    let title = egui::Rect::from_min_max(
                        egui::pos2(x, r.top()),
                        egui::pos2(r.right() - 151., r.bottom()),
                    );
                    let painter = ui.painter().with_clip_rect(title);
                    painter.text(
                        egui::pos2(x, r.center().y - 10.),
                        egui::Align2::LEFT_CENTER,
                        now.as_ref().map_or("Rustifly", |n| &n.title),
                        theme::bold(15.),
                        p.text,
                    );
                    if let Some(n) = &now {
                        painter.text(
                            egui::pos2(x, r.center().y + 10.),
                            egui::Align2::LEFT_CENTER,
                            &n.subtitle,
                            theme::medium(13.),
                            p.secondary,
                        );
                        let mut bar = title.shrink2(egui::vec2(0., 2.));
                        bar.set_top(bar.bottom() - 2.);
                        painter.rect_filled(bar, 1., p.outline);
                        bar.set_width(
                            bar.width()
                                * (n.position_ms as f32 / n.duration_ms.max(1) as f32).min(1.),
                        );
                        painter.rect_filled(bar, 1., p.accent);
                    }
                    if ui
                        .interact(
                            egui::Rect::from_min_max(r.min, title.max),
                            key().with("drag"),
                            egui::Sense::drag(),
                        )
                        .drag_started()
                    {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                    }
                    let playing = now.as_ref().is_some_and(|n| n.playing);
                    for (i, (icon, action)) in [
                        (Icon::SkipBackFilled, Some(Action::Previous)),
                        (
                            if playing {
                                Icon::PauseFilled
                            } else {
                                Icon::PlayFilled
                            },
                            Some(Action::TogglePlay),
                        ),
                        (Icon::SkipForwardFilled, Some(Action::Next)),
                        (Icon::X, None),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let b = egui::Rect::from_center_size(
                            egui::pos2(r.right() - 127. + 37. * i as f32, r.center().y),
                            egui::Vec2::splat(35.),
                        );
                        let response = ui
                            .interact(b, key().with(("mini-control", i)), egui::Sense::click())
                            .on_hover_text(if de {
                                ["Zurück", "Play / Pause", "Weiter", "Schließen"][i]
                            } else {
                                ["Previous", "Play / Pause", "Next", "Close"][i]
                            });
                        let (hover, down) = theme::button_feedback(ui, &response);
                        let ink = if i == 3 { p.secondary } else { p.text };
                        let color = ink.lerp_to_gamma(p.accent, hover);
                        let size = if i == 1 { 24. } else { 17. };
                        theme::paint_icon(
                            ui,
                            icon,
                            b,
                            theme::feedback_size(ui, size, hover, down),
                            color,
                        );
                        theme::focus_ring(ui, &response);
                        if response.clicked() {
                            if let Some(action) = action {
                                app.actions.push(action);
                            } else {
                                app.studio_session.mini = false;
                            }
                        }
                    }
                });
        },
    );
}

fn player(app: &mut App, ui: &mut Ui) -> bool {
    let t = label(app.locale == Locale::German);
    let p = app.palette;
    inspector::show(app, ui);
    ui.separator();
    let mut dirty = ui
        .checkbox(
            &mut app.studio.gaming,
            t(
                "Gaming-Modus bei inaktivem Fenster",
                "Gaming mode when unfocused",
            ),
        )
        .changed();
    ui.horizontal_wrapped(|ui| {
        if theme::pill_button(ui, &p, "Mini-Player", app.studio_session.mini).clicked() {
            app.studio_session.mini = !app.studio_session.mini;
        }
        dirty |= ui
            .checkbox(&mut app.studio.mini_plain, t("Ohne Cover", "Hide artwork"))
            .changed();
        let mut pin = !app.studio.mini_unpinned;
        if ui
            .checkbox(&mut pin, t("Immer im Vordergrund", "Always on top"))
            .changed()
        {
            app.studio.mini_unpinned = !pin;
            dirty = true;
        }
    });
    ui.horizontal_wrapped(|ui| {
        let mut opacity = if app.studio.mini_opacity == 0 {
            94
        } else {
            app.studio.mini_opacity
        };
        if ui
            .add(
                egui::Slider::new(&mut opacity, 50..=100)
                    .suffix(" %")
                    .text(t("Deckkraft des Mini-Players", "Mini player opacity")),
            )
            .changed()
        {
            app.studio.mini_opacity = opacity;
            dirty = true;
        }
    });
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        if theme::pill_button(
            ui,
            &p,
            t("Lyrics-Fenster", "Lyrics window"),
            app.studio_session.lyric_window,
        )
        .clicked()
        {
            app.studio_session.lyric_window = !app.studio_session.lyric_window;
            if app.studio_session.lyric_window {
                app.request_lyrics();
            }
        }
    });
    dirty |= inspector::companion_editor(app, ui);
    ui.separator();
    theme::text(
        ui,
        t("Wiederholung A–B", "A–B loop"),
        theme::bold(18.),
        p.text,
    );
    if let Some(n) = app.now_playing()
        && n.can_control
    {
        let point = app
            .studio_session
            .loop_point
            .as_ref()
            .filter(|(uri, _, _)| uri == &n.uri);
        let b = point.is_some_and(|(_, _, b)| b.is_none());
        ui.horizontal_wrapped(|ui| {
            if theme::pill_button(
                ui,
                &p,
                if b {
                    t("B setzen", "Set B")
                } else {
                    t("A setzen", "Set A")
                },
                true,
            )
            .clicked()
            {
                app.actions
                    .push(Action::Studio(Command::Loop(Some(n.position_ms))));
            }
            if let Some((_, a, b)) = point {
                let stamp =
                    |ms: u32| format!("{}:{:02}.{}", ms / 60000, ms / 1000 % 60, ms / 100 % 10);
                ui.label(format!(
                    "{} – {}",
                    stamp(*a),
                    b.map_or_else(|| "…".into(), stamp)
                ));
                if theme::soft_button(ui, &p, None, t("Löschen", "Clear"), false).clicked() {
                    app.actions.push(Action::Studio(Command::Loop(None)));
                }
            }
        });
    } else {
        ui.label(t("Keine aktive Wiedergabe", "Nothing playing"));
    }
    ui.separator();
    theme::text(
        ui,
        t("Lokale Wiedergabe", "Local playback"),
        theme::bold(18.),
        p.text,
    );
    dirty |= ui
        .add(
            egui::Slider::new(&mut app.studio.overlap, 0..=180)
                .suffix(" ms")
                .text(t("Überblendung", "Crossfade")),
        )
        .changed();
    let device = app.settings.audio_device.as_deref().unwrap_or_default();
    ui.horizontal_wrapped(|ui| {
        if ui
            .button(t(
                "EQ für diesen Ausgang speichern",
                "Save EQ for this output",
            ))
            .clicked()
        {
            app.actions.push(Action::Studio(Command::BindDevice(true)));
        }
        if app.studio.eq.contains_key(device)
            && theme::soft_button(ui, &p, None, t("Zuordnung entfernen", "Unbind"), false).clicked()
        {
            app.actions.push(Action::Studio(Command::BindDevice(false)));
        }
    });
    if ui
        .button(t("Ausgänge aktualisieren", "Refresh outputs"))
        .clicked()
    {
        app.actions.push(Action::ListOutputDevices);
    }
    if let Some(devices) = app.output_devices.get() {
        ui.label(t("Automatisch wechseln", "Auto-switch"));
        if crate::theme::choice(ui, app.studio.preferred.is_none(), t("Aus", "Off")).clicked() {
            app.actions.push(Action::Studio(Command::Prefer(None)));
        }
        for d in devices {
            if crate::theme::choice(
                ui,
                app.studio.preferred.as_ref() == Some(&d.id.to_string()),
                &d.name,
            )
            .clicked()
            {
                app.actions
                    .push(Action::Studio(Command::Prefer(Some(d.id.to_string()))));
            }
        }
    }
    dirty
}

#[derive(Default, Clone)]
struct Hits {
    query: String,
    explicit: bool,
    revision: u64,
    len: usize,
    visited: usize,
    exact: Vec<usize>,
    near: Vec<usize>,
}
fn search_text(text: &str) -> String {
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    text.chars()
        .flat_map(char::to_lowercase)
        .filter_map(|ch| {
            Some(match ch {
                'á' | 'à' | 'ä' | 'â' | 'å' | 'ã' => 'a',
                'é' | 'è' | 'ê' | 'ë' => 'e',
                'í' | 'ì' | 'î' | 'ï' => 'i',
                'ö' | 'ó' | 'ò' | 'ô' | 'ø' | 'õ' => 'o',
                'ü' | 'ú' | 'ù' | 'û' => 'u',
                'ñ' => 'n',
                'ç' => 'c',
                'š' => 's',
                'ž' => 'z',
                'ý' | 'ÿ' => 'y',
                '\u{300}'..='\u{36f}' => return None,
                other => other,
            })
        })
        .collect()
}

fn words_match(query: &str, text: &str) -> Option<bool> {
    let mut near = false;
    for term in query.split_whitespace() {
        if text.contains(term) {
            continue;
        }
        if near
            || !text
                .split(|ch: char| !ch.is_alphanumeric())
                .any(|word| typo(term, word))
        {
            return None;
        }
        near = true;
    }
    Some(near)
}

fn typo(a: &str, b: &str) -> bool {
    if a.is_ascii() && b.is_ascii() {
        return one_edit(a.as_bytes(), b.as_bytes());
    }
    if a.len().abs_diff(b.len()) > 4 {
        return false;
    }
    one_edit(
        &a.chars().collect::<Vec<_>>(),
        &b.chars().collect::<Vec<_>>(),
    )
}

fn one_edit<T: PartialEq>(a: &[T], b: &[T]) -> bool {
    if a.len() < 4 || a.len().abs_diff(b.len()) > 1 {
        return false;
    }
    let (a, b) = if a.len() >= b.len() { (a, b) } else { (b, a) };
    let i = a.iter().zip(b).take_while(|(c, d)| c == d).count();
    if i == b.len() {
        return true;
    }
    if a.len() != b.len() {
        return a[i + 1..] == b[i..];
    }
    a[i + 1..] == b[i + 1..]
        || (i + 1 < a.len() && a[i] == b[i + 1] && a[i + 1] == b[i] && a[i + 2..] == b[i + 2..])
}
#[derive(Default, Clone)]
struct SearchIndex {
    revision: u64,
    len: usize,
    bytes: usize,
    entries: std::collections::HashMap<usize, String>,
}
pub(super) fn instant(app: &mut App, ui: &mut Ui) -> bool {
    let query = search_text(app.search.query.trim());
    let list = &app.library.liked;
    if query.len() < 2 || list.items.is_empty() {
        return false;
    }
    let id = key().with(("local-hits", app.user_id()));
    let index_id = id.with("search-index");
    let mut index = ui
        .ctx()
        .data_mut(|d| d.remove_temp::<SearchIndex>(index_id))
        .unwrap_or_default();
    if index.revision != list.revision || index.len != list.items.len() {
        index = SearchIndex {
            revision: list.revision,
            len: list.items.len(),
            ..Default::default()
        };
    }
    let mut hits = ui
        .ctx()
        .data_mut(|d| d.remove_temp::<Hits>(id))
        .unwrap_or_default();
    if hits.explicit != app.settings.allow_explicit
        || hits.query != query
        || hits.revision != list.revision
        || hits.len != list.items.len()
    {
        hits = Hits {
            query: query.clone(),
            explicit: app.settings.allow_explicit,
            revision: list.revision,
            len: list.items.len(),
            ..Hits::default()
        };
    }
    let end = (hits.visited + 512).min(hits.len);
    for i in hits.visited..end {
        if hits.exact.len() >= 4 {
            break;
        }
        let track = &list.items[i].track;
        if track.uri.is_empty() || (!app.settings.allow_explicit && track.explicit) {
            continue;
        }
        let temp;
        let text = if let Some(s) = index.entries.get(&i) {
            s.as_str()
        } else {
            let mut s = search_text(&track.name);
            if let Some(album) = &track.album {
                s.push(' ');
                s.push_str(&search_text(&album.name));
            }
            for artist in &track.artists {
                s.push(' ');
                s.push_str(&search_text(&artist.name));
            }
            let charge = s.capacity() + 64;
            if index.bytes + charge <= 256 * 1024 {
                index.bytes += charge;
                index.entries.entry(i).or_insert(s).as_str()
            } else {
                temp = s;
                temp.as_str()
            }
        };
        match words_match(&query, text) {
            Some(false) => hits.exact.push(i),
            Some(true) if hits.near.len() < 4 => hits.near.push(i),
            _ => {}
        }
    }
    hits.visited = end;
    if end < hits.len && hits.exact.len() < 4 {
        ui.ctx().request_repaint();
    }
    let any = !hits.exact.is_empty() || !hits.near.is_empty();
    if any {
        theme::text(
            ui,
            label(app.locale == Locale::German)("Aus deinen Lieblingssongs", "From Liked Songs"),
            theme::bold(17.),
            app.palette.text,
        );
        for &i in hits.exact.iter().chain(&hits.near).take(4) {
            let t = &list.items[i].track;
            if ui
                .push_id((t.uri.as_str(), i), |ui| {
                    crate::theme::choice(
                        ui,
                        false,
                        format!(
                            "{}  ·  {}",
                            t.name,
                            t.artists.first().map_or("", |a| &a.name)
                        ),
                    )
                })
                .inner
                .clicked()
            {
                app.actions.push(Action::PlayUris {
                    uris: vec![t.uri.clone()],
                    index: 0,
                });
            }
        }
        ui.add_space(12.);
    }
    ui.ctx().data_mut(|d| {
        d.insert_temp(id, hits);
        d.insert_temp(index_id, index);
    });
    any
}

#[cfg(test)]
mod tests {
    #[test]
    fn search_combines_artist_and_track_and_forgives_one_typo() {
        let text = super::search_text("Déjà Vu Björk");
        assert_eq!(super::words_match("bjork deja", &text), Some(false));
        assert_eq!(super::words_match("bjork djae", &text), None);
        assert_eq!(super::words_match("bjrok deja", &text), Some(true));
        assert_eq!(super::words_match("bjrok deaj", &text), None);
    }
    #[test]
    fn typo_tolerates_one_edit_only() {
        for text in ["bonbo", "bonobbo", "bonibo", "bonboo"] {
            assert!(super::typo(text, "bonobo"));
        }
        assert!(!super::typo("bimbo", "bonobo"));
        assert!(!super::typo("moon", "boonx"));
        assert!(super::typo("grüen", "grüne"));
        assert!(!super::typo("grün", "blau"));
    }
}
