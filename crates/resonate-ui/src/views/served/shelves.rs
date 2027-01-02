use gpui::{
    AnyElement, Context, Div, ElementId, FontWeight, SharedString, Stateful, div, prelude::*, px,
    rems, rgb,
};
use resonate_providers::ShelfTitle;

use crate::{
    Drawn,
    icons::Icon,
    serving::{HomeShelf, HomeStanding, Place, Row},
    theme,
    views::{
        hint::Names as _,
        home::{SHELVES_PADDING, home_shelf},
        kit::{self, Casts as _, EndsInAnEllipsis as _, Reading as _, Tone},
        menu, mosaic,
        pointed::{self, LitUnderThePointer as _},
        root::{RootView, framed_cover},
        scrollbar::Scrollbars,
        spoken::{self, Spoken as _},
    },
    words,
};

const SERVICE_HOME_CELL: &str = "service-home-cell";

const A_CELLS_PITCH_PAST_ITS_SIDE_AT_MOST: f32 = 32.0;

const SCREENFULS_OF_COVERS_ASKED: usize = 2;

const SERVICE_HOME_STRIPS: [&str; 32] = [
    "service-home-0",
    "service-home-1",
    "service-home-2",
    "service-home-3",
    "service-home-4",
    "service-home-5",
    "service-home-6",
    "service-home-7",
    "service-home-8",
    "service-home-9",
    "service-home-10",
    "service-home-11",
    "service-home-12",
    "service-home-13",
    "service-home-14",
    "service-home-15",
    "service-home-16",
    "service-home-17",
    "service-home-18",
    "service-home-19",
    "service-home-20",
    "service-home-21",
    "service-home-22",
    "service-home-23",
    "service-home-24",
    "service-home-25",
    "service-home-26",
    "service-home-27",
    "service-home-28",
    "service-home-29",
    "service-home-30",
    "service-home-31",
];

fn shelf_title(title: &ShelfTitle) -> SharedString {
    match title {
        ShelfTitle::Said(said) => SharedString::from(said.clone()),
        ShelfTitle::RecentlyPlayed => words::service_home::recently_played().into(),
        ShelfTitle::HeavyRotation => words::service_home::heavy_rotation().into(),
    }
}

fn place_of(row: &Row) -> Option<Place> {
    match row {
        Row::Album(album) => Some(Place::Album {
            location: album.location.clone(),
            name: album.name.clone(),
        }),
        Row::Mix(mix) => Some(Place::Mix {
            location: mix.location.clone(),
            name: mix.name.clone(),
        }),
        Row::Station(station) => Some(Place::Station {
            location: station.location.clone(),
            name: station.name.clone(),
            about: station.artist.clone(),
            cover: station.cover.clone(),
        }),
        Row::Artist(artist) => Some(Place::Artist {
            location: artist.location.clone(),
            name: artist.name.clone(),
        }),
        Row::Song(_) | Row::Broadcast(_) | Row::Heading(_) => None,
    }
}

struct Told {
    name: String,
    about: Option<String>,
    press: &'static str,
    plays: bool,
}

fn told(row: &Row) -> Option<Told> {
    let (name, about, press, plays) = match row {
        Row::Album(album) => (
            album.name.clone(),
            album.artist.clone(),
            words::service_home::open_album_hint(),
            true,
        ),
        Row::Mix(mix) => (
            mix.name.clone(),
            mix.artist.clone(),
            words::service_home::open_mix_hint(),
            true,
        ),
        Row::Station(station) => (
            station.name.clone(),
            station.artist.clone(),
            words::served::open_station_hint(),
            true,
        ),
        Row::Broadcast(broadcast) => (
            broadcast.name.clone(),
            broadcast.artist.clone(),
            words::served::listen_hint(),
            false,
        ),
        Row::Artist(artist) => (
            artist.name.clone(),
            None,
            words::service_home::open_artist_hint(),
            false,
        ),
        Row::Song(song) => (
            song.title.clone(),
            song.artist_line(),
            words::service_home::play_hint(),
            false,
        ),
        Row::Heading(_) => return None,
    };

    Some(Told {
        name,
        about: about.filter(|about| !about.trim().is_empty()),
        press,
        plays,
    })
}

impl RootView {
    pub(crate) fn service_home_shelves(&mut self, cx: &mut Context<Self>) -> Vec<Div> {
        self.server
            .update(cx, |server, cx| server.ask_for_the_home(cx));

        let server = self.server.read(cx);

        if !server.has_a_home() {
            return Vec::new();
        }

        let shelves = server.home_shelves();
        let standing = server.home_standing();
        let service = server.home_service().unwrap_or_default();

        if shelves.is_empty() {
            return self.service_home_standing(standing, &service, cx);
        }

        let several = shelves
            .iter()
            .any(|shelf| shelf.service != shelves[0].service);

        shelves
            .iter()
            .zip(SERVICE_HOME_STRIPS)
            .enumerate()
            .map(|(index, (shelf, strip))| {
                self.service_home_shelf(index, strip, shelf, several, cx)
            })
            .collect()
    }

    fn service_home_standing(
        &self,
        standing: HomeStanding,
        service: &str,
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        match standing {
            HomeStanding::Unasked | HomeStanding::Reading => vec![
                home_shelf(SharedString::from(service.to_owned()))
                    .debug_selector(|| "service-home-reading".to_owned())
                    .child(kit::figure(words::service_home::reading(service))),
            ],

            HomeStanding::Failed { failure, .. } => vec![
                home_shelf(SharedString::from(service.to_owned()))
                    .debug_selector(|| "service-home-failed".to_owned())
                    .child(kit::trouble_offering(
                        Icon::Radio,
                        failure.says(),
                        Some(failure.advises(false)),
                        self.in_the_pane_ring(
                            kit::button(
                                "service-home-try-again",
                                None,
                                words::service_home::try_again(),
                                words::service_home::try_again_hint(service),
                                Tone::Outlined,
                            ),
                            |this, _, cx| {
                                this.server
                                    .update(cx, |server, cx| server.read_the_home_again(cx));
                            },
                            cx,
                        ),
                    )),
            ],

            HomeStanding::Read(_) => Vec::new(),
        }
    }

    fn service_home_shelf(
        &mut self,
        shelf_index: usize,
        strip: &'static str,
        shelf: &HomeShelf,
        several: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let scroll = self.browsing.read(cx).shelf(strip);
        let pitch = self.grid_side() + A_CELLS_PITCH_PAST_ITS_SIDE_AT_MOST;
        let scrolled = -f32::from(scroll.offset().x).min(0.0);

        let first_seen = (scrolled / pitch).floor() as usize;
        let pictured =
            first_seen..first_seen + (self.grid_columns() + 1) * SCREENFULS_OF_COVERS_ASKED;
        let cells: Vec<AnyElement> = shelf
            .rows
            .iter()
            .enumerate()
            .filter_map(|(index, row)| {
                self.service_home_cell(shelf_index, index, row, pictured.contains(&index), cx)
                    .map(IntoElement::into_any_element)
            })
            .collect();
        let refreshes = (shelf_index == 0).then(|| self.service_home_refresh(&shelf.service, cx));

        let named = div()
            .flex_in_reading_order()
            .items_baseline()
            .gap_2()
            .min_w(px(0.0))
            .child(kit::shelf_name(shelf_title(&shelf.title)))
            .when(several, |named| {
                named.child(kit::figure(SharedString::from(shelf.service.clone())))
            })
            .child(div().flex_1())
            .children(refreshes);

        let shelf = div()
            .id(strip)
            .flex()
            .flex_col()
            .gap_3()
            .child(div().flex().flex_col().gap_0p5().child(named).when_some(
                shelf.reason.clone(),
                |heading, reason| {
                    heading.child(
                        div()
                            .text_size(px(theme::text_sm()))
                            .text_color(rgb(theme::muted()))
                            .truncate()
                            .ends_in_an_ellipsis()
                            .child(SharedString::from(reason)),
                    )
                },
            ))
            .child(
                div()
                    .mx(px(-SHELVES_PADDING))
                    .child(Scrollbars::of(cx).strip(strip, scroll, cells)),
            );

        div().child(shelf)
    }

    fn service_home_refresh(&self, service: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        self.in_the_pane_ring(
            kit::worded_on_the_margin(kit::button(
                "service-home-refresh",
                Some(Icon::Undo),
                words::service_home::refresh(),
                words::service_home::refresh_hint(service),
                Tone::Ghost,
            )),
            |this, _, cx| {
                this.server
                    .update(cx, |server, cx| server.read_the_home_again(cx));
            },
            cx,
        )
    }

    fn service_home_cell(
        &mut self,
        shelf_index: usize,
        index: usize,
        row: &Row,
        pictured: bool,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let told = told(row)?;
        let location = row.location()?.clone();
        let side = self.grid_side();
        let art = pictured
            .then(|| {
                self.server.update(cx, |server, cx| {
                    server.cover(&location, row.cover(), Drawn::InAGrid, cx)
                })
            })
            .flatten();
        let named = format!("{SERVICE_HOME_CELL}-{shelf_index}-{index}");
        let cell_id = ElementId::Name(SharedString::from(named.clone()));
        let pointed = pointed::is_pointed_at(&cell_id);
        let said = spoken::joined([
            told.name.as_str(),
            told.about.as_deref().unwrap_or_default(),
        ]);

        let playing = location.clone();
        let pressed = row.clone();
        let menued = row.clone();
        let play_named = format!("service-home-play-{shelf_index}-{index}");

        let frame = div()
            .relative()
            .rounded(px(mosaic::ART_ROUNDING))
            .group_hover(SERVICE_HOME_CELL, |frame| frame.casting(kit::Cast::Short))
            .child(framed_cover(art, side))
            .when(told.plays, |frame| {
                frame.child(
                    kit::play_on_the_art(
                        ElementId::Name(SharedString::from(play_named.clone())),
                        words::service_home::play_hint(),
                    )
                    .debug_selector(move || play_named.clone())
                    .absolute()
                    .bottom_2()
                    .inset_at_the_end(rems(0.5))
                    .opacity(0.0)
                    .group_hover(SERVICE_HOME_CELL, |mark| mark.opacity(1.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.play_what_the_server_holds(playing.clone(), cx);
                    })),
                )
            });
        let words_of = div()
            .flex()
            .flex_col()
            .gap_0p5()
            .min_w(px(0.0))
            .child(
                div()
                    .text_size(px(theme::text_sm()))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(if pointed {
                        theme::accent()
                    } else {
                        theme::text()
                    }))
                    .truncate()
                    .ends_in_an_ellipsis()
                    .child(SharedString::from(told.name)),
            )
            .when_some(told.about, |column, about| {
                column.child(
                    div()
                        .text_size(px(theme::text_xs()))
                        .text_color(rgb(theme::muted()))
                        .truncate()
                        .ends_in_an_ellipsis()
                        .child(SharedString::from(about)),
                )
            });

        let cell = div()
            .id(cell_id.clone())
            .debug_selector(move || named.clone())
            .follows_the_pointer(cell_id)
            .group(SERVICE_HOME_CELL)
            .listed_as(move || said.clone())
            .flex()
            .flex_none()
            .flex_col()
            .gap_2p5()
            .w(px(side))
            .rounded(px(mosaic::ART_ROUNDING))
            .cursor_pointer()
            .names(told.press)
            .child(frame)
            .child(words_of);

        Some(menu::opens_a_menu(
            self.in_the_pane_ring(
                cell,
                move |this, _, cx| this.press_on_a_service_home(pressed.clone(), cx),
                cx,
            ),
            move |this, at, cx| this.served_row_menu(at, &menued, None, cx),
            cx,
        ))
    }

    fn press_on_a_service_home(&mut self, pressed: Row, cx: &mut Context<Self>) {
        match place_of(&pressed) {
            Some(place) => self.open_beyond_the_search(place, cx),

            None => {
                if let Some(location) = pressed.location() {
                    self.play_what_the_server_holds(location.clone(), cx);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc, LazyLock,
        atomic::{AtomicBool, Ordering},
    };

    use gpui::TestAppContext;
    use resonate_core::{MediaLocation, SourceId};
    use resonate_providers::{Error, ProviderOp, Result};

    use super::*;
    use crate::{
        Online, Pane,
        driven::Driven,
        served::{
            ServedAlbum, ServedArtist, ServedCover, ServedFound, ServedShelf, ServedShelved,
            ServedSong, Serves,
        },
    };

    static APPLE_MUSIC: LazyLock<SourceId> =
        LazyLock::new(|| SourceId::new("apple-music").expect("a source"));

    fn at(key: &str) -> MediaLocation {
        MediaLocation::from_uri(&format!("apple-music:{key}")).expect("an apple music location")
    }

    fn served(key: &str, name: &str, about: &str) -> ServedAlbum {
        ServedAlbum {
            location: at(key),
            name: name.to_owned(),
            artist: Some(about.to_owned()),
            year: None,
            songs: None,
            cover: Some(ServedCover(format!("art:{key}"))),
        }
    }

    struct Homely {
        turned_away: AtomicBool,
    }

    impl Homely {
        fn answering() -> Arc<Self> {
            Arc::new(Self {
                turned_away: AtomicBool::new(false),
            })
        }

        fn turning_away() -> Arc<Self> {
            Arc::new(Self {
                turned_away: AtomicBool::new(true),
            })
        }
    }

    impl Serves for Homely {
        fn scheme(&self) -> &SourceId {
            &APPLE_MUSIC
        }

        fn title(&self) -> &str {
            "Apple Music"
        }

        fn names(&self, location: &MediaLocation) -> bool {
            location.source() == &*APPLE_MUSIC
        }

        fn artists(&self) -> Result<Vec<ServedArtist>> {
            Ok(Vec::new())
        }

        fn albums_of(&self, _: &MediaLocation) -> Result<Vec<ServedAlbum>> {
            Ok(Vec::new())
        }

        fn songs_of(&self, _: &MediaLocation) -> Result<Vec<ServedSong>> {
            Ok(Vec::new())
        }

        fn search(&self, _: &str) -> Result<ServedFound> {
            Ok(ServedFound::default())
        }

        fn expand(
            &self,
            named: &MediaLocation,
            _: &(dyn Fn() -> bool + Sync),
        ) -> Result<Vec<MediaLocation>> {
            Ok(vec![named.clone()])
        }

        fn has_a_home(&self) -> bool {
            true
        }

        fn home(&self) -> Result<Vec<ServedShelf>> {
            if self.turned_away.swap(false, Ordering::SeqCst) {
                return Err(Error::Unwelcome {
                    provider: APPLE_MUSIC.clone(),
                    op: ProviderOp::Browse,
                    code: 401,
                });
            }

            Ok(vec![
                ServedShelf {
                    title: ShelfTitle::RecentlyPlayed,
                    reason: None,
                    items: vec![ServedShelved::Album(served(
                        "album/1440",
                        "Slow Water",
                        "Example Band",
                    ))],
                },
                ServedShelf {
                    title: ShelfTitle::Said("Made for You".to_owned()),
                    reason: Some("Updated every week".to_owned()),
                    items: vec![
                        ServedShelved::Mix(served("mix/pl.pm-1", "Favourites Mix", "Apple Music")),
                        ServedShelved::Station(served("mix/ra.u-1", "Your Station", "Apple Music")),
                    ],
                },
            ])
        }

        fn cover(&self, _: &MediaLocation, _: Option<&ServedCover>, _: u32) -> Result<Vec<u8>> {
            Err(Error::Unreadable {
                provider: APPLE_MUSIC.clone(),
                op: ProviderOp::Cover,
            })
        }
    }

    fn signed_in() -> Online {
        Online {
            enabled: true,
            ..Online::default()
        }
    }

    fn at_home(cx: &mut TestAppContext, service: Arc<Homely>) -> Driven {
        let mut driven = Driven::serving(cx, vec![service], signed_in());

        driven.click("tab-home");
        driven.settle();
        driven
    }

    fn shelves_read(driven: &mut Driven) -> usize {
        driven.read(|root, cx| root.server.read(cx).home_shelves().len())
    }

    #[gpui::test]
    fn a_services_home_is_drawn_on_home_beside_an_empty_library_and_an_album_opens_in_the_services(
        cx: &mut TestAppContext,
    ) {
        let mut driven = at_home(cx, Homely::answering());

        driven.until(|root, cx| !root.server.read(cx).home_shelves().is_empty());
        driven.settle();

        assert_eq!(shelves_read(&mut driven), 2);
        assert!(driven.cx.debug_bounds("service-home-cell-0-0").is_some());
        assert!(driven.cx.debug_bounds("service-home-cell-1-1").is_some());
        assert!(driven.cx.debug_bounds("service-home-refresh").is_some());
        assert!(
            driven
                .cx
                .debug_bounds("choose-the-primary-folder")
                .is_some()
        );

        driven.click("service-home-cell-0-0");
        driven.settle();

        assert_eq!(driven.read(|root, _| root.pane), Pane::Server);
        assert_eq!(
            driven.read(|root, cx| root.server.read(cx).place().clone()),
            Place::Album {
                location: at("album/1440"),
                name: "Slow Water".to_owned(),
            }
        );
    }

    #[gpui::test]
    fn a_home_the_service_turned_away_says_so_and_is_read_again_on_a_press(
        cx: &mut TestAppContext,
    ) {
        let mut driven = at_home(cx, Homely::turning_away());

        driven.until(|root, cx| {
            matches!(
                root.server.read(cx).home_standing(),
                HomeStanding::Failed { .. }
            )
        });
        driven.settle();

        assert!(driven.cx.debug_bounds("service-home-failed").is_some());

        driven.click("service-home-try-again");
        driven.until(|root, cx| !root.server.read(cx).home_shelves().is_empty());
        driven.settle();

        assert!(driven.cx.debug_bounds("service-home-failed").is_none());
        assert!(driven.cx.debug_bounds("service-home-cell-1-0").is_some());
    }

    #[test]
    fn a_shelf_the_service_names_keeps_its_words_and_one_of_ours_is_worded_here() {
        assert_eq!(
            shelf_title(&ShelfTitle::Said("Made for You".to_owned())).as_ref(),
            "Made for You"
        );
        assert_eq!(
            shelf_title(&ShelfTitle::RecentlyPlayed).as_ref(),
            words::service_home::recently_played()
        );
    }
}
