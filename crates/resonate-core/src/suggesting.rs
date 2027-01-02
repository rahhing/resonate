use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub enum SuggestionAlgorithm {
    #[default]
    Resonate,
    Tidal,
    YoutubeMusic,
}

impl SuggestionAlgorithm {
    pub const ALL: [Self; 3] = [Self::Resonate, Self::Tidal, Self::YoutubeMusic];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Resonate => "resonate",
            Self::Tidal => "tidal",
            Self::YoutubeMusic => "youtube-music",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|algorithm| algorithm.as_str() == text)
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::Resonate => "Resonate",
            Self::Tidal => "TIDAL",
            Self::YoutubeMusic => "YouTube Music",
        }
    }
}

pub trait Lined: Copy + Ord + std::fmt::Debug + 'static {
    const ALL: &'static [Self];

    fn as_str(self) -> &'static str;

    fn on_as_built(self) -> bool;

    fn parse(text: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|lined| lined.as_str() == text)
    }
}

impl Lined for SuggestionAlgorithm {
    const ALL: &'static [Self] = &Self::ALL;

    fn as_str(self) -> &'static str {
        Self::as_str(self)
    }

    fn on_as_built(self) -> bool {
        self == Self::Resonate
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub enum HomeShelf {
    JumpBackIn,
    NewReleases,
    ServiceHomes,
    ForYou,
    Explore,
    Rediscover,
    Listening,
    Eras,
    Genres,
    Artists,
    Sound,
    ListenTogether,
}

impl HomeShelf {
    pub const ALL: [Self; 12] = [
        Self::JumpBackIn,
        Self::NewReleases,
        Self::ServiceHomes,
        Self::ForYou,
        Self::Explore,
        Self::Rediscover,
        Self::Listening,
        Self::Eras,
        Self::Genres,
        Self::Artists,
        Self::Sound,
        Self::ListenTogether,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::JumpBackIn => "jump-back-in",
            Self::NewReleases => "new-releases",
            Self::ServiceHomes => "services",
            Self::ForYou => "for-you",
            Self::Explore => "explore",
            Self::Rediscover => "rediscover",
            Self::Listening => "listening",
            Self::Eras => "eras",
            Self::Genres => "genres",
            Self::Artists => "artists",
            Self::Sound => "sound",
            Self::ListenTogether => "listen-together",
        }
    }
}

impl Lined for HomeShelf {
    const ALL: &'static [Self] = &Self::ALL;

    fn as_str(self) -> &'static str {
        Self::as_str(self)
    }

    fn on_as_built(self) -> bool {
        true
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lineup<T: Lined> {
    order: Vec<T>,
    off: BTreeSet<T>,
}

impl<T: Lined> Default for Lineup<T> {
    fn default() -> Self {
        Self {
            order: T::ALL.to_vec(),
            off: T::ALL
                .iter()
                .copied()
                .filter(|lined| !lined.on_as_built())
                .collect(),
        }
    }
}

impl<T: Lined> Lineup<T> {
    pub fn of(order: &[T], off: Option<&[T]>) -> Self {
        let mut seen = BTreeSet::new();

        let order = order
            .iter()
            .chain(T::ALL)
            .copied()
            .filter(|lined| seen.insert(*lined))
            .collect();
        let off = off.map_or_else(|| Self::default().off, |off| off.iter().copied().collect());

        Self { order, off }
    }

    pub fn order(&self) -> &[T] {
        &self.order
    }

    pub fn is_on(&self, lined: T) -> bool {
        !self.off.contains(&lined)
    }

    pub fn on(&self) -> Vec<T> {
        self.order
            .iter()
            .copied()
            .filter(|lined| self.is_on(*lined))
            .collect()
    }

    pub fn off(&self) -> Vec<T> {
        self.off.iter().copied().collect()
    }

    pub fn place_of(&self, lined: T) -> Option<usize> {
        self.order.iter().position(|held| *held == lined)
    }

    #[must_use]
    pub fn moved(&self, lined: T, onto: usize) -> Self {
        let mut order: Vec<T> = self
            .order
            .iter()
            .copied()
            .filter(|held| *held != lined)
            .collect();

        order.insert(onto.min(order.len()), lined);
        Self {
            order,
            off: self.off.clone(),
        }
    }

    #[must_use]
    pub fn switched(&self, lined: T, on: bool) -> Self {
        let mut off = self.off.clone();

        if on {
            off.remove(&lined);
        } else {
            off.insert(lined);
        }
        Self {
            order: self.order.clone(),
            off,
        }
    }

    pub fn is_ordered_as_built(&self) -> bool {
        self.order == T::ALL
    }

    pub fn is_switched_as_built(&self) -> bool {
        self.off == Self::default().off
    }

    pub fn is_as_built(&self) -> bool {
        self.is_ordered_as_built() && self.is_switched_as_built()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lineup_keeps_every_entry_once_in_the_order_given_then_as_built() {
        let lineup = Lineup::of(
            &[
                HomeShelf::Explore,
                HomeShelf::Explore,
                HomeShelf::NewReleases,
            ],
            None,
        );

        assert_eq!(lineup.order().len(), HomeShelf::ALL.len());
        assert_eq!(
            &lineup.order()[..3],
            [
                HomeShelf::Explore,
                HomeShelf::NewReleases,
                HomeShelf::JumpBackIn
            ]
        );
        assert!(lineup.is_switched_as_built());
        assert!(!lineup.is_ordered_as_built());
    }

    #[test]
    fn a_lineup_moved_and_switched_says_so_and_comes_back_as_built() {
        let built = Lineup::<SuggestionAlgorithm>::default();

        let moved = built.moved(SuggestionAlgorithm::YoutubeMusic, 0);
        let switched = moved.switched(SuggestionAlgorithm::YoutubeMusic, true);

        assert_eq!(built.on(), [SuggestionAlgorithm::Resonate]);
        assert!(built.is_as_built());
        assert_eq!(
            switched.on(),
            [
                SuggestionAlgorithm::YoutubeMusic,
                SuggestionAlgorithm::Resonate
            ]
        );
        assert_eq!(moved.place_of(SuggestionAlgorithm::YoutubeMusic), Some(0));
        assert!(!moved.is_ordered_as_built());
        assert!(!switched.is_switched_as_built());
        assert_eq!(
            switched
                .switched(SuggestionAlgorithm::YoutubeMusic, false)
                .moved(SuggestionAlgorithm::YoutubeMusic, 99),
            built
        );
    }

    #[test]
    fn every_home_shelf_reads_back_from_its_spelling() {
        for shelf in HomeShelf::ALL {
            assert_eq!(<HomeShelf as Lined>::parse(shelf.as_str()), Some(shelf));
        }
    }

    #[test]
    fn every_algorithm_reads_back_from_its_spelling_and_resonates_own_is_the_default() {
        for algorithm in SuggestionAlgorithm::ALL {
            assert_eq!(
                SuggestionAlgorithm::parse(algorithm.as_str()),
                Some(algorithm)
            );
        }

        assert_eq!(SuggestionAlgorithm::parse("Tidal"), None);
        assert_eq!(
            SuggestionAlgorithm::default(),
            SuggestionAlgorithm::Resonate
        );
    }
}
