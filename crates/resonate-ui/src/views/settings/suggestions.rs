use gpui::{
    BorrowAppContext as _, Context, Div, ElementId, SharedString, Stateful, div, prelude::*, rgb,
};
use resonate_core::{HomeShelf, Lined, Lineup, SuggestionAlgorithm};
use resonate_library::SuggestionKind;

use crate::{
    ResonateApp, Setting,
    icons::{self, Icon},
    theme,
    views::{
        kit::{self, Bleeds as _, Found as _, Press, Reading as _},
        reorder::{Ghost, Step},
        root::RootView,
        settings::{Rows, note},
        spoken::Spoken as _,
    },
    words,
};

pub(crate) const fn kind_shelved_as(shelf: HomeShelf) -> Option<SuggestionKind> {
    match shelf {
        HomeShelf::ForYou => Some(SuggestionKind::ForYou),
        HomeShelf::Rediscover => Some(SuggestionKind::Rediscover),
        HomeShelf::Listening => Some(SuggestionKind::Listening),
        HomeShelf::Eras => Some(SuggestionKind::Eras),
        HomeShelf::Genres => Some(SuggestionKind::Genres),
        HomeShelf::Artists => Some(SuggestionKind::Artists),
        HomeShelf::Sound => Some(SuggestionKind::Sound),
        HomeShelf::JumpBackIn
        | HomeShelf::NewReleases
        | HomeShelf::ServiceHomes
        | HomeShelf::Explore
        | HomeShelf::ListenTogether => None,
    }
}

pub(crate) fn kinds_shown(app: &ResonateApp) -> Vec<SuggestionKind> {
    app.online
        .home_shelves
        .on()
        .into_iter()
        .filter_map(kind_shelved_as)
        .collect()
}

trait Ranked: Lined {
    const STEM: &'static str;

    fn title(self) -> &'static str;

    fn meaning(self) -> &'static str;

    fn lineup(app: &ResonateApp) -> &Lineup<Self>;

    fn wear(app: &mut ResonateApp, lineup: Lineup<Self>);

    fn ordered(lineup: &Lineup<Self>) -> Setting;

    fn switched(lineup: &Lineup<Self>) -> Setting;
}

impl Ranked for SuggestionAlgorithm {
    const STEM: &'static str = "picked-by";

    fn title(self) -> &'static str {
        Self::title(self)
    }

    fn meaning(self) -> &'static str {
        match self {
            Self::Resonate => words::suggestions::suggested_by_resonate(),
            Self::Tidal => words::suggestions::suggested_by_tidal(),
            Self::YoutubeMusic => words::suggestions::suggested_by_youtube_music(),
        }
    }

    fn lineup(app: &ResonateApp) -> &Lineup<Self> {
        &app.online.suggestions
    }

    fn wear(app: &mut ResonateApp, lineup: Lineup<Self>) {
        app.online.suggestions = lineup;
    }

    fn ordered(lineup: &Lineup<Self>) -> Setting {
        Setting::SuggestionOrder(lineup.order().to_vec())
    }

    fn switched(lineup: &Lineup<Self>) -> Setting {
        Setting::SuggestionsOff(lineup.off())
    }
}

impl Ranked for HomeShelf {
    const STEM: &'static str = "home-shelf";

    fn title(self) -> &'static str {
        match self {
            Self::JumpBackIn => words::home::jump_back_in(),
            Self::NewReleases => words::suggestions::new_releases(),
            Self::ServiceHomes => words::settings_suggestions::shelf_service_homes(),
            Self::Explore => words::settings_suggestions::shelf_explore(),
            Self::ListenTogether => words::home::listen_together(),
            Self::ForYou
            | Self::Rediscover
            | Self::Listening
            | Self::Eras
            | Self::Genres
            | Self::Artists
            | Self::Sound => kind_shelved_as(self).map_or("", SuggestionKind::name),
        }
    }

    fn meaning(self) -> &'static str {
        match self {
            Self::JumpBackIn => words::settings_suggestions::shelf_jump_back_in_means(),
            Self::NewReleases => words::settings_suggestions::shelf_new_releases_means(),
            Self::ServiceHomes => words::settings_suggestions::shelf_service_homes_means(),
            Self::ForYou => words::settings_suggestions::shelf_for_you_means(),
            Self::Explore => words::settings_suggestions::shelf_explore_means(),
            Self::Rediscover => words::settings_suggestions::shelf_rediscover_means(),
            Self::Listening => words::settings_suggestions::shelf_listening_means(),
            Self::Eras => words::settings_suggestions::shelf_eras_means(),
            Self::Genres => words::settings_suggestions::shelf_genres_means(),
            Self::Artists => words::settings_suggestions::shelf_artists_means(),
            Self::Sound => words::settings_suggestions::shelf_sound_means(),
            Self::ListenTogether => words::settings_suggestions::shelf_listen_together_means(),
        }
    }

    fn lineup(app: &ResonateApp) -> &Lineup<Self> {
        &app.online.home_shelves
    }

    fn wear(app: &mut ResonateApp, lineup: Lineup<Self>) {
        app.online.home_shelves = lineup;
    }

    fn ordered(lineup: &Lineup<Self>) -> Setting {
        Setting::HomeOrder(lineup.order().to_vec())
    }

    fn switched(lineup: &Lineup<Self>) -> Setting {
        Setting::HomeOff(lineup.off())
    }
}

#[derive(Clone, Copy, Debug)]
struct Carried<T>(T);

#[derive(Clone, Copy, Debug)]
struct Standing<T> {
    entry: T,
    place: usize,
    on: bool,
    last: bool,
}

fn row_id<T: Ranked>(entry: T) -> String {
    format!("{}-{}", T::STEM, entry.as_str())
}

impl RootView {
    fn wear_the_lineup<T: Ranked>(
        &mut self,
        lineup: Lineup<T>,
        setting: &Setting,
        cx: &mut Context<Self>,
    ) {
        cx.update_global::<ResonateApp, _>(|global, _| T::wear(global, lineup));
        self.store(setting, cx);
        cx.refresh_windows();
    }

    fn switch_in_the_lineup<T: Ranked>(&mut self, entry: T, on: bool, cx: &mut Context<Self>) {
        let standing = T::lineup(cx.global::<ResonateApp>());

        if standing.is_on(entry) == on {
            return;
        }

        let lineup = standing.switched(entry, on);
        let setting = T::switched(&lineup);

        self.wear_the_lineup(lineup, &setting, cx);
    }

    fn rank_in_the_lineup<T: Ranked>(&mut self, entry: T, onto: usize, cx: &mut Context<Self>) {
        let standing = T::lineup(cx.global::<ResonateApp>());
        let lineup = standing.moved(entry, onto);

        if lineup == *standing {
            return;
        }

        let setting = T::ordered(&lineup);

        self.wear_the_lineup(lineup, &setting, cx);
    }

    fn step_in_the_lineup<T: Ranked>(&mut self, entry: T, step: Step, cx: &mut Context<Self>) {
        let Some(place) = T::lineup(cx.global::<ResonateApp>()).place_of(entry) else {
            return;
        };

        let onto = match step {
            Step::Above => place.saturating_sub(1),
            Step::Below => place + 1,
        };

        self.rank_in_the_lineup(entry, onto, cx);
    }

    pub(super) fn put_the_suggestions_back(&mut self, cx: &mut Context<Self>) {
        cx.update_global::<ResonateApp, _>(|global, _| {
            global.online.suggestions = Lineup::default();
        });
        cx.refresh_windows();
    }

    pub(super) fn put_the_home_back(&mut self, cx: &mut Context<Self>) {
        cx.update_global::<ResonateApp, _>(|global, _| {
            global.online.home_shelves = Lineup::default();
        });
        cx.refresh_windows();
    }

    pub(super) fn explore_group(&mut self, cx: &mut Context<Self>) -> Rows {
        let explore = !cx.global::<ResonateApp>().online.explore_disabled;

        kit::rows().child(self.in_the_ring(
            "show-explore",
            kit::switch_row(
                words::suggestions::show_explore(),
                words::suggestions::show_explore_detail(),
                explore,
                "show-explore",
            ),
            move |this, _, cx| this.set_explore(!explore, cx),
            cx,
        ))
    }

    pub(super) fn picked_by_group(&mut self, cx: &mut Context<Self>) -> Rows {
        let explore = !cx.global::<ResonateApp>().online.explore_disabled;
        let rows = self
            .lineup_rows::<SuggestionAlgorithm>(cx)
            .note(words::settings_suggestions::picked_by_note());

        if explore {
            return rows;
        }
        rows.child(note(words::settings_suggestions::picked_by_explore_off()))
    }

    pub(super) fn home_shelves_group(&mut self, cx: &mut Context<Self>) -> Rows {
        self.lineup_rows::<HomeShelf>(cx)
            .note(words::settings_suggestions::home_note())
    }

    fn lineup_rows<T: Ranked>(&mut self, cx: &mut Context<Self>) -> Rows {
        let lineup = T::lineup(cx.global::<ResonateApp>()).clone();
        let order = lineup.order();

        let standings: Vec<Standing<T>> = order
            .iter()
            .enumerate()
            .map(|(place, entry)| Standing {
                entry: *entry,
                place,
                on: lineup.is_on(*entry),
                last: place + 1 == order.len(),
            })
            .collect();

        standings.into_iter().fold(kit::rows(), |rows, standing| {
            rows.child(self.lineup_row(standing, cx))
        })
    }

    fn lineup_row<T: Ranked>(&self, standing: Standing<T>, cx: &mut Context<Self>) -> Div {
        let Standing {
            entry, place, last, ..
        } = standing;

        div()
            .flex_in_reading_order()
            .items_center()
            .gap_2()
            .child(self.lineup_switch(standing, cx))
            .child(self.lineup_step(entry, Step::Above, place > 0, cx))
            .child(self.lineup_step(entry, Step::Below, !last, cx))
    }

    fn lineup_switch<T: Ranked>(
        &self,
        standing: Standing<T>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let Standing {
            entry, place, on, ..
        } = standing;
        let id = row_id(entry);
        let element = ElementId::from(SharedString::from(id.clone()));
        let title = entry.title();

        let said = if on {
            words::settings_suggestions::turn_off_hint(title)
        } else {
            words::settings_suggestions::turn_on_hint(title)
        };
        let shade = if on { theme::text() } else { theme::muted() };
        let state = if on {
            words::settings_suggestions::turned_on()
        } else {
            words::settings_suggestions::turned_off()
        };

        let row = div()
            .id(element.clone())
            .found_as(&element)
            .named_as(gpui::Role::Switch, title, &said)
            .thrown(on)
            .flex_1()
            .min_w_0()
            .flex_in_reading_order()
            .items_center()
            .gap_3()
            .bleeds()
            .cursor_pointer()
            .hover(|row| row.bg(rgb(theme::hover())))
            .child(icons::icon(Icon::Grip, theme::row_control_icon(), theme::faint()).flex_none())
            .child(kit::figure((place + 1).to_string()).flex_none())
            .child(kit::named(title, entry.meaning()).text_color(rgb(shade)))
            .child(kit::figure(state).flex_none())
            .child(kit::switch(SharedString::from(format!("{id}-track")), on));

        self.in_the_ring_at(
            id,
            row,
            move |this, _, cx| this.switch_in_the_lineup(entry, !on, cx),
            cx,
        )
        .on_drag(Carried(entry), |carried, under, _, cx| {
            let title = SharedString::from(carried.0.title());

            cx.new(|_| Ghost::of_one(title, under))
        })
        .drag_over::<Carried<T>>(|style, _, _, _| style.bg(rgb(theme::hover())))
        .on_drop(cx.listener(move |this, carried: &Carried<T>, _, cx| {
            this.rank_in_the_lineup(carried.0, place, cx);
        }))
    }

    fn lineup_step<T: Ranked>(
        &self,
        entry: T,
        step: Step,
        has_room: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let title = entry.title();
        let (ending, icon, saying) = match step {
            Step::Above => (
                "up",
                Icon::ArrowUp,
                words::settings_suggestions::move_up_hint(title),
            ),
            Step::Below => (
                "down",
                Icon::ArrowDown,
                words::settings_suggestions::move_down_hint(title),
            ),
        };
        let id = format!("{}-{ending}", row_id(entry));
        let press = if has_room {
            Press::Takes
        } else {
            Press::Greyed
        };

        let button = kit::icon_button_when(press, SharedString::from(id.clone()), icon, saying);

        if !has_room {
            return button;
        }
        self.in_the_ring_at(
            id,
            button,
            move |this, _, cx| this.step_in_the_lineup(entry, step, cx),
            cx,
        )
    }
}
