use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{Context, Task};
use resonate_providers::ShelfTitle;

use super::{Failure, Row, ServerModel};
use crate::served::{ServedShelf, ServedShelved, Serves};

const A_HOME_IS_KEPT_FOR: Duration = Duration::from_secs(30 * 60);
const A_FAILED_HOME_IS_ASKED_AGAIN_AFTER: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HomeShelf {
    pub(crate) service: String,
    pub(crate) title: ShelfTitle,
    pub(crate) reason: Option<String>,
    pub(crate) rows: Arc<[Row]>,
}

impl HomeShelf {
    fn of(service: &str, shelf: ServedShelf) -> Option<Self> {
        let rows: Arc<[Row]> = shelf.items.into_iter().map(row_of).collect();

        (!rows.is_empty()).then(|| Self {
            service: service.to_owned(),
            title: shelf.title,
            reason: shelf.reason.filter(|reason| !reason.trim().is_empty()),
            rows,
        })
    }
}

fn row_of(item: ServedShelved) -> Row {
    match item {
        ServedShelved::Album(album) => Row::Album(album),
        ServedShelved::Artist(artist) => Row::Artist(artist),
        ServedShelved::Song(song) => Row::Song(song),
        ServedShelved::Mix(mix) => Row::Mix(mix),
        ServedShelved::Station(station) => Row::Station(station),
        ServedShelved::Broadcast(broadcast) => Row::Broadcast(broadcast),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HomeStanding {
    Unasked,
    Reading,
    Read(Instant),
    Failed { failure: Failure, at: Instant },
}

impl HomeStanding {
    fn is_due(self, now: Instant) -> bool {
        match self {
            Self::Unasked => true,
            Self::Reading => false,
            Self::Read(at) => now.saturating_duration_since(at) >= A_HOME_IS_KEPT_FOR,

            Self::Failed { at, .. } => {
                now.saturating_duration_since(at) >= A_FAILED_HOME_IS_ASKED_AGAIN_AFTER
            }
        }
    }
}

pub(crate) struct Homes {
    shelves: Arc<[HomeShelf]>,
    standing: HomeStanding,
    reading: u64,
    _read: Option<Task<()>>,
}

impl Default for Homes {
    fn default() -> Self {
        Self {
            shelves: Arc::from([]),
            standing: HomeStanding::Unasked,
            reading: 0,
            _read: None,
        }
    }
}

struct HomesRead {
    shelves: Vec<HomeShelf>,
    failure: Option<Failure>,
}

fn homes_of(services: &[Arc<dyn Serves>]) -> HomesRead {
    let mut read = HomesRead {
        shelves: Vec::new(),
        failure: None,
    };

    for serves in services {
        match serves.home() {
            Ok(home) => read.shelves.extend(
                home.into_iter()
                    .filter_map(|shelf| HomeShelf::of(serves.title(), shelf)),
            ),

            Err(error) => {
                tracing::warn!(%error, "a service's home could not be read");
                read.failure.get_or_insert(Failure::of(&error));
            }
        }
    }
    read
}

impl ServerModel {
    pub(crate) fn has_a_home(&self) -> bool {
        self.services.iter().any(|serves| serves.has_a_home())
    }

    pub(crate) fn home_service(&self) -> Option<String> {
        self.services
            .iter()
            .find(|serves| serves.has_a_home())
            .map(|serves| serves.title().to_owned())
    }

    pub(crate) fn home_shelves(&self) -> Arc<[HomeShelf]> {
        Arc::clone(&self.homes.shelves)
    }

    pub(crate) fn home_standing(&self) -> HomeStanding {
        self.homes.standing
    }

    pub(crate) fn ask_for_the_home(&mut self, cx: &mut Context<Self>) {
        if self.has_a_home() && self.homes.standing.is_due(Instant::now()) {
            self.read_the_home(cx);
        }
    }

    pub(crate) fn read_the_home_again(&mut self, cx: &mut Context<Self>) {
        if self.has_a_home() && self.homes.standing != HomeStanding::Reading {
            self.read_the_home(cx);
        }
    }

    pub(super) fn forget_the_home(&mut self) {
        let reading = self.homes.reading + 1;

        self.homes = Homes {
            reading,
            ..Homes::default()
        };
    }

    fn read_the_home(&mut self, cx: &mut Context<Self>) {
        self.homes.reading += 1;

        let serial = self.homes.reading;
        let services: Vec<Arc<dyn Serves>> = self
            .services
            .iter()
            .filter(|serves| serves.has_a_home())
            .cloned()
            .collect();
        let read = cx
            .background_executor()
            .spawn(async move { homes_of(&services) });

        self.homes.standing = HomeStanding::Reading;
        self.homes._read = Some(cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |this, cx| {
                if this.homes.reading != serial {
                    return;
                }

                let at = Instant::now();

                match (read.shelves.is_empty(), read.failure) {
                    (true, Some(failure)) => {
                        this.homes.standing = HomeStanding::Failed { failure, at };
                    }

                    _ => {
                        this.homes.shelves = read.shelves.into();
                        this.homes.standing = HomeStanding::Read(at);
                    }
                }

                cx.notify();
            });
        }));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_home_read_is_kept_for_a_while_and_a_failed_one_asked_again_sooner() {
        let now = Instant::now();
        let later = |by: Duration| now + by;

        assert!(HomeStanding::Unasked.is_due(now));
        assert!(!HomeStanding::Reading.is_due(later(A_HOME_IS_KEPT_FOR)));
        assert!(!HomeStanding::Read(now).is_due(later(A_FAILED_HOME_IS_ASKED_AGAIN_AFTER)));
        assert!(HomeStanding::Read(now).is_due(later(A_HOME_IS_KEPT_FOR)));
        assert!(
            HomeStanding::Failed {
                failure: Failure::Unreached,
                at: now
            }
            .is_due(later(A_FAILED_HOME_IS_ASKED_AGAIN_AFTER))
        );
    }
}
