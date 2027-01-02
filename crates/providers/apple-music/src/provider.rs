use std::{io, sync::Arc, time::Duration};

use resonate_core::{MediaLocation, Service, SourceId, titles::Rating};
use resonate_providers::{
    Album, AlbumSongs, Artist, ArtistAlbums, ArtistNames, Choosing, Delivery, Error as SeamError,
    Extension, Found, Id, Identity, Listed, Mix, MixSongs, Named, Obtained, Opened, Opening,
    PlaysInPlace, Provider, ProviderOp, Radio as Listings, Result as SeamResult, Shelf, ShelfTitle,
    Shelved, Song, Streamed, not_offered,
};
use serde::Deserialize;
use serde_json::Value;

use crate::{
    AppleClient, AudioFormat, ClientConfig, Error, KeySource, Result, SessionStore,
    home::{self, Recommended},
    link::AppleLink,
    model::{
        AlbumResource, ArtistResource, ArtworkUrl, PlaylistResource, SongResource, StationFormat,
        StationResource,
    },
    radio::{self, Radio},
    stations::{Kind, is_a_station, kind_of},
    stream,
};

const APPLE_MUSIC: &str = "apple-music";
const DELIVERED_AS: &str = "m4a";
const STREAMED_AS: &str = "audio/mp4";
const SEARCH_AT_MOST: usize = 25;
const TRACKS_TRIED_AT_MOST: usize = 5;
const ARTWORK_SIDE: u32 = 600;
const ARTWORK_SIDE_AT_LEAST: u32 = 300;
const ARTWORK_SIDE_AT_MOST: u32 = 1200;
const ARTWORK_BEGINS: &str = "art:";
const ARTWORK_HOST_ENDS: &str = ".mzstatic.com";
const SHELVED_AT_MOST: usize = 40;

pub struct AppleMusic {
    source: SourceId,
    client: AppleClient,
    store: SessionStore,
    keys: Arc<dyn KeySource>,
    format: AudioFormat,
}

impl AppleMusic {
    pub fn from_session(store: SessionStore) -> Result<Self> {
        let session = store
            .load()
            .ok_or_else(|| Error::Session("no Apple Music session; sign in first".into()))?;
        let storefront = session_storefront(&session);
        let client = AppleClient::new(ClientConfig {
            storefront,
            ..ClientConfig::default()
        })?;

        client.set_credentials(session.credentials());

        let http = client.http_client();
        let cert_path = store
            .path()
            .parent()
            .map(|dir| dir.join("apple-music-cert.der"))
            .unwrap_or_else(|| std::path::PathBuf::from("apple-music-cert.der"));

        let keys = Arc::new(crate::FpsKeySource::new(http, store.clone(), cert_path));
        let source = SourceId::new(APPLE_MUSIC).unwrap_or_else(|_| SourceId::local());
        Ok(Self {
            source,
            client,
            store,
            keys,
            format: AudioFormat::HiRes,
        })
    }

    pub fn with_parts(
        client: AppleClient,
        store: SessionStore,
        keys: Arc<dyn KeySource>,
        format: AudioFormat,
    ) -> Self {
        let source = SourceId::new(APPLE_MUSIC).unwrap_or_else(|_| SourceId::local());
        Self {
            source,
            client,
            store,
            keys,
            format,
        }
    }

    pub fn unready(store: SessionStore) -> Self {
        let client = AppleClient::new(ClientConfig::default()).expect("apple client");
        let http = client.http_client();
        let cert_path = store
            .path()
            .parent()
            .map(|dir| dir.join("apple-music-cert.der"))
            .unwrap_or_else(|| std::path::PathBuf::from("apple-music-cert.der"));

        let keys = Arc::new(crate::FpsKeySource::new(http, store.clone(), cert_path));
        let source = SourceId::new(APPLE_MUSIC).unwrap_or_else(|_| SourceId::local());
        Self {
            source,
            client,
            store,
            keys,
            format: AudioFormat::HiRes,
        }
    }

    pub fn with_format(mut self, format: AudioFormat) -> Self {
        self.format = format;
        self
    }

    pub fn session(&self) -> Result<crate::Session> {
        self.store
            .load()
            .ok_or_else(|| Error::Session("no Apple Music session; sign in first".into()))
    }

    fn ready(&self) -> Result<()> {
        let session = self.session()?;

        self.client.set_credentials(session.credentials());
        self.client
            .ensure_token(crate::web_token::DEFAULT_REFRESH_SKEW)?;
        self.client.set_storefront(&session_storefront(&session));

        let credentials = self.client.credentials();

        if credentials.developer_token != session.developer_token
            && !credentials.developer_token.is_empty()
        {
            let mut updated = session.clone();

            updated.developer_token = credentials.developer_token;
            updated.expires_at = credentials.expires_at.and_then(|time| {
                time.duration_since(std::time::UNIX_EPOCH)
                    .ok()
                    .map(|duration| duration.as_secs())
            });
            self.store.refresh(&session, &updated)?;
        }
        Ok(())
    }

    fn seam(&self, op: ProviderOp, error: Error) -> SeamError {
        seam(&self.source, op, error)
    }

    fn seam_find(&self, op: ProviderOp, error: Error) -> SeamError {
        if let Error::Rejected { status: 404, .. } = &error {
            return SeamError::TurnedAway {
                provider: self.source.clone(),
                op,
                code: 404,
            };
        }
        self.seam(op, error)
    }

    fn cover_url_for(&self, cover: &Id, side: u32) -> Result<Option<String>> {
        let text = cover.as_str();
        let artwork = |artwork: Option<&ArtworkUrl>| {
            artwork.map(|artwork| artwork.sized(ARTWORK_SIDE, ARTWORK_SIDE))
        };

        if let Some(url) = text.strip_prefix(ARTWORK_BEGINS) {
            let side = side.clamp(ARTWORK_SIDE_AT_LEAST, ARTWORK_SIDE_AT_MOST);
            let artwork = ArtworkUrl {
                url: url.to_owned(),
                ..ArtworkUrl::default()
            };

            return Ok(is_apples_artwork(url).then(|| artwork.sized(side, side)));
        }

        if let Some(id) = text.strip_prefix("album:") {
            return Ok(artwork(self.client.album(id)?.attributes.artwork.as_ref()));
        }

        if let Some(id) = text.strip_prefix("artist:") {
            return Ok(artwork(self.client.artist(id)?.attributes.artwork.as_ref()));
        }

        if let Some(id) = text.strip_prefix("playlist:") {
            return Ok(artwork(
                self.client.playlist(id)?.attributes.artwork.as_ref(),
            ));
        }

        if let Some(id) = text.strip_prefix("station:") {
            return Ok(artwork(
                self.client.station(id)?.attributes.artwork.as_ref(),
            ));
        }

        if let Some(id) = text.strip_prefix("song:") {
            let song = self.client.song(id)?;

            if let Some(album) = song
                .relationships
                .albums
                .data
                .first()
                .or_else(|| song.relationships.album.data.first())
            {
                if let Some(found) = artwork(album.attributes.artwork.as_ref()) {
                    return Ok(Some(found));
                }
            }

            return Ok(artwork(song.attributes.artwork.as_ref()));
        }
        Ok(None)
    }

    fn art_of(artwork: Option<&ArtworkUrl>) -> Option<Id> {
        let artwork = artwork?;

        is_apples_artwork(&artwork.url)
            .then(|| Id::new(&format!("{ARTWORK_BEGINS}{}", artwork.url)))
            .flatten()
    }

    fn shelved(item: &Value) -> Option<Shelved> {
        let kind = item.get("type").and_then(Value::as_str)?;

        if home::is_nameless(item) {
            return None;
        }

        let catalog_id = item
            .pointer("/attributes/playParams/catalogId")
            .and_then(Value::as_str)
            .map(str::to_owned);

        match kind {
            "albums" | "library-albums" => {
                let mut resource = AlbumResource::deserialize(item).ok()?;

                let art = Self::art_of(resource.attributes.artwork.as_ref());

                if let Some(catalog_id) = catalog_id {
                    resource.id = catalog_id;
                }

                let mut album = Self::album_of(&resource)?;

                album.cover = art.or(album.cover);
                Some(Shelved::Album(album))
            }

            "playlists" | "library-playlists" => {
                let resource = PlaylistResource::deserialize(item).ok()?;
                let cover = Self::art_of(resource.attributes.artwork.as_ref());

                Some(Shelved::Mix {
                    mix: Self::mix_of(resource)?,
                    cover,
                })
            }

            "stations" => {
                let station = StationResource::deserialize(item).ok()?;

                if !station.is_playable() {
                    return None;
                }

                let cover = Self::art_of(station.attributes.artwork.as_ref());
                let mix = Self::station_as_a_mix(&station)?;

                Some(match kind_of(&station) {
                    Kind::OfSongs => Shelved::Station { mix, cover },
                    Kind::Live | Kind::Show => Shelved::Broadcast { mix, cover },
                })
            }

            "artists" => {
                let resource = ArtistResource::deserialize(item).ok()?;
                let mut artist = Self::artist_of(&resource)?;

                artist.cover = Self::art_of(resource.attributes.artwork.as_ref()).or(artist.cover);
                Some(Shelved::Artist(artist))
            }

            "songs" | "library-songs" => {
                let resource = SongResource::deserialize(item).ok()?;
                let art = Self::art_of(resource.attributes.artwork.as_ref());
                let mut song = Self::song_of(resource)?;

                song.cover = art.or(song.cover);
                Some(Shelved::Song(song))
            }

            _ => None,
        }
    }

    fn shelf_of(title: ShelfTitle, reason: Option<String>, items: &[Value]) -> Option<Shelf> {
        let items: Vec<Shelved> = items
            .iter()
            .filter_map(Self::shelved)
            .take(SHELVED_AT_MOST)
            .collect();

        (!items.is_empty()).then_some(Shelf {
            title,
            reason,
            items,
        })
    }

    fn history(&self, read: Result<Vec<Value>>, said: &str) -> Vec<Value> {
        match read {
            Ok(pages) => home::items_on(&pages),

            Err(error) => {
                tracing::warn!(%error, said, "part of Apple Music's home could not be read");
                Vec::new()
            }
        }
    }

    fn filled_in(&self, lists: &mut [&mut [Value]]) {
        let asked = home::nameless_by_kind(lists.iter().map(|list| &**list));
        let mut found = Vec::new();

        for (kind, ids) in &asked {
            match self.client.resources_by_ids(kind, ids) {
                Ok(read) => found.extend(read),

                Err(error) => {
                    tracing::warn!(%error, kind, "items on Apple Music's home could not be named");
                }
            }
        }

        let found = home::found_by_reference(found);

        for list in lists.iter_mut() {
            home::filled_in(list, &found);
        }
    }

    fn song_of(resource: SongResource) -> Option<Song> {
        let id = Id::new(resource.playback_id())?;
        let attributes = resource.attributes;
        let title = attributes.name;
        let artists = ArtistNames::of(attributes.artist_name.split(", "));

        let rating = Rating::of(
            match attributes.content_rating.as_deref() {
                Some("explicit") => Some(Rating::Explicit),
                Some("clean") => Some(Rating::Clean),
                _ => None,
            },
            &title,
            None,
        );
        let cover = resource
            .relationships
            .albums
            .data
            .first()
            .or_else(|| resource.relationships.album.data.first())
            .and_then(|album| Id::new(&album.id))
            .and_then(|id| Id::new(&format!("album:{id}")));
        Some(Song {
            id,
            title,
            artists,
            album: (!attributes.album_name.is_empty()).then_some(attributes.album_name),
            disc: attributes.disc_number,
            track: attributes.track_number,
            length: attributes.duration_in_millis.map(Duration::from_millis),
            suffix: Some(DELIVERED_AS.to_string()),
            cover,
            favourite: None,
            rating,
        })
    }

    fn album_of(resource: &AlbumResource) -> Option<Album> {
        let attributes = &resource.attributes;
        let rating = Rating::of(None, &attributes.name, None);
        Some(Album {
            id: Id::new(&resource.id)?,
            name: attributes.name.clone(),
            artist: (!attributes.artist_name.is_empty()).then(|| attributes.artist_name.clone()),
            year: attributes
                .release_date
                .as_deref()
                .and_then(|date| date.get(..4))
                .and_then(|year| year.parse().ok()),
            songs: attributes.track_count.or_else(|| {
                let count = resource.track_list().data.len() as u32;
                (count > 0).then_some(count)
            }),
            cover: Id::new(&format!("album:{}", resource.id)),
            rating,
        })
    }

    fn artist_of(resource: &ArtistResource) -> Option<Artist> {
        Some(Artist {
            id: Id::new(&resource.id)?,
            name: resource.attributes.name.clone(),
            albums: None,
            cover: Id::new(&format!("artist:{}", resource.id)),
        })
    }

    fn album_songs(&self, resource: AlbumResource) -> Result<AlbumSongs> {
        let album =
            Self::album_of(&resource).ok_or_else(|| Error::NoRendition(resource.id.clone()))?;
        let songs = resource
            .track_list()
            .data
            .iter()
            .cloned()
            .filter_map(Self::song_of)
            .collect();
        Ok(AlbumSongs { album, songs })
    }

    fn found_from_search(&self, body: crate::model::SearchResponseBody) -> Found {
        let albums = body.albums.map(|list| list.data).unwrap_or_default();
        let artists = body.artists.map(|list| list.data).unwrap_or_default();
        let songs = body.songs.map(|list| list.data).unwrap_or_default();
        let playlists = body.playlists.map(|list| list.data).unwrap_or_default();
        let stations = body.stations.map(|list| list.data).unwrap_or_default();
        Found {
            artists: artists.iter().filter_map(Self::artist_of).collect(),
            albums: albums.iter().filter_map(Self::album_of).collect(),
            songs: songs.into_iter().filter_map(Self::song_of).collect(),
            mixes: stations
                .iter()
                .filter(|station| station.is_playable())
                .filter_map(Self::station_as_a_mix)
                .chain(playlists.into_iter().filter_map(Self::mix_of))
                .collect(),
        }
    }

    fn station_as_a_mix(station: &StationResource) -> Option<Mix> {
        let attributes = &station.attributes;
        let notes = &attributes.editorial_notes;
        Some(Mix {
            id: Id::new(&station.id)?,
            name: attributes.name.clone(),
            subtitle: notes
                .tagline
                .clone()
                .or_else(|| notes.short.clone())
                .filter(|text| !text.trim().is_empty()),
        })
    }

    fn sent_as_one_song(station: &StationResource) -> Option<Song> {
        let attributes = &station.attributes;
        Some(Song {
            title: attributes.name.clone(),
            length: attributes
                .duration_in_millis
                .filter(|_| !attributes.is_live)
                .map(Duration::from_millis),
            cover: Id::new(&format!("station:{}", station.id)),
            ..Song::only(Id::new(&station.id)?)
        })
    }

    fn station_songs(&self, id: &Id) -> SeamResult<MixSongs> {
        let op = ProviderOp::Browse;

        self.ready().map_err(|error| self.seam(op, error))?;

        let station = self
            .client
            .station(id.as_str())
            .map_err(|error| self.seam(op, error))?;
        let mix = Self::station_as_a_mix(&station).ok_or_else(|| not_offered(&self.source, op))?;
        let songs = match station.format() {
            StationFormat::Tracks => self
                .client
                .next_songs_of(id.as_str())
                .map_err(|error| self.seam(op, error))?
                .into_iter()
                .filter_map(Self::song_of)
                .collect(),
            StationFormat::Stream => Self::sent_as_one_song(&station).into_iter().collect(),
            StationFormat::Unknown => return Err(not_offered(&self.source, op)),
        };
        Ok(MixSongs { mix, songs })
    }

    fn stations_offered(&self) -> Result<Vec<StationResource>> {
        let (own, listed) = std::thread::scope(|scope| {
            let own = scope.spawn(|| self.client.own_stations());
            let listed = self.client.radio_page();
            (own.join(), listed)
        });
        let own = own.unwrap_or_else(|_| Ok(Vec::new()));

        let answered = match (own, listed) {
            (Ok(own), Ok(listed)) => [own, listed].concat(),

            (Ok(answered), Err(error)) | (Err(error), Ok(answered)) => {
                tracing::warn!(%error, "some of Apple Music's stations could not be listed");
                answered
            }

            (Err(_), Err(error)) => return Err(error),
        };
        Ok(answered
            .into_iter()
            .filter(StationResource::is_playable)
            .collect())
    }

    fn mix_of(resource: crate::model::PlaylistResource) -> Option<Mix> {
        Some(Mix {
            id: Id::new(&resource.id)?,
            name: resource.attributes.name.clone(),
            subtitle: resource
                .attributes
                .curator_name
                .or_else(|| {
                    resource
                        .attributes
                        .description
                        .as_ref()
                        .map(|text| text.text().to_owned())
                })
                .filter(|text| !text.trim().is_empty()),
        })
    }

    fn playlist_songs(&self, id: &Id, op: ProviderOp) -> SeamResult<MixSongs> {
        self.ready().map_err(|error| self.seam(op, error))?;

        let playlist = self
            .client
            .playlist(id.as_str())
            .map_err(|error| self.seam(op, error))?;
        let mix = Self::mix_of(playlist.clone()).ok_or_else(|| not_offered(&self.source, op))?;
        let songs = playlist
            .track_list()
            .data
            .iter()
            .cloned()
            .filter_map(Self::song_of)
            .collect();
        Ok(MixSongs { mix, songs })
    }

    fn tracks_for(&self, identity: &Identity) -> SeamResult<Vec<Id>> {
        let mut choosing = Choosing::default();
        let wordings = identity.wordings();

        for words in &wordings {
            let searched = self
                .client
                .search(words, "songs", SEARCH_AT_MOST as u32)
                .map_err(|error| self.seam_find(ProviderOp::Search, error))?;
            let songs = searched.songs.map(|list| list.data).unwrap_or_default();

            for song in songs {
                let Some(id) = Id::new(song.playback_id()) else {
                    continue;
                };
                let attributes = &song.attributes;
                let listed = Listed {
                    isrcs: attributes.isrc.as_deref().into_iter().collect(),
                    title: attributes.name.as_str(),
                    version: None,
                    artists: attributes.artist_name.split(", ").collect(),
                    length: attributes.duration_in_millis.map(Duration::from_millis),
                    stated: match attributes.content_rating.as_deref() {
                        Some("explicit") => Some(Rating::Explicit),
                        Some("clean") => Some(Rating::Clean),
                        _ => None,
                    },
                };

                choosing.weigh(identity, &listed, id);
            }

            if choosing.holds_a_taken_listing() {
                break;
            }
        }
        Ok(choosing
            .ranked()
            .into_iter()
            .map(|(id, _)| id)
            .take(TRACKS_TRIED_AT_MOST)
            .collect())
    }

    fn open_reader(&self, id: &str) -> Result<stream::HlsReader> {
        self.ready()?;
        Ok(stream::open_stream(
            &self.client,
            Arc::clone(&self.keys),
            id,
            None,
            self.format,
            true,
        )?
        .open_reader())
    }

    fn linked_id(identity: &Identity) -> Option<String> {
        let link = identity.track_on(Service::AppleMusic)?;
        match AppleLink::parse(link)? {
            AppleLink::Song(id) => Some(id),
            AppleLink::Album { song, id } => song.or(Some(id)),
            _ => None,
        }
    }

    fn delivered(&self, id: Id) -> SeamResult<Option<Delivery>> {
        let key = id.as_str().to_owned();
        let store = self.store.clone();
        let keys = Arc::clone(&self.keys);
        let format = self.format;
        let source = self.source.clone();
        Ok(Some(Delivery::Stream {
            key: format!("track/{}", id.as_str()).into_boxed_str(),
            extension: Extension::new(DELIVERED_AS)?,
            opening: Opening::new(move || {
                let reader = open_reader_from(&store, keys, format, &key)
                    .map_err(|error| seam(&source, ProviderOp::Download, error))?;
                Ok(Opened::Reading {
                    reader: Box::new(reader),
                    length: None,
                })
            }),
        }))
    }
}

fn is_apples_artwork(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|parsed| {
        parsed.scheme() == "https"
            && parsed.username().is_empty()
            && parsed.password().is_none()
            && parsed
                .host_str()
                .is_some_and(|host| host.ends_with(ARTWORK_HOST_ENDS))
    })
}

fn session_storefront(session: &crate::Session) -> String {
    session
        .storefront
        .as_deref()
        .and_then(|value| crate::auth::catalog_storefront(Some(value)))
        .or_else(|| {
            session
                .storefront
                .clone()
                .filter(|value| value.len() == 2 && value.chars().all(|c| c.is_ascii_alphabetic()))
        })
        .unwrap_or_else(|| "us".to_string())
}

fn seam(provider: &SourceId, op: ProviderOp, error: Error) -> SeamError {
    match error {
        Error::Rejected { status: 401, .. } => SeamError::Unwelcome {
            provider: provider.clone(),
            op,
            code: 401,
        },

        Error::KeyRefused(_) => SeamError::Unwelcome {
            provider: provider.clone(),
            op,
            code: 402,
        },

        Error::Rejected { status, .. } => SeamError::Refused {
            provider: provider.clone(),
            op,
            status,
        },

        Error::NoRendition(_) | Error::BadToken | Error::TokenNotFound => not_offered(provider, op),

        Error::NoUserToken | Error::Session(_) => SeamError::Unwelcome {
            provider: provider.clone(),
            op,
            code: 401,
        },

        other => SeamError::Io {
            provider: provider.clone(),
            op,
            source: io::Error::other(other.to_string()),
        },
    }
}

fn open_reader_from(
    store: &SessionStore,
    keys: Arc<dyn KeySource>,
    format: AudioFormat,
    id: &str,
) -> Result<stream::HlsReader> {
    let session = store
        .load()
        .ok_or_else(|| Error::Session("no Apple Music session".into()))?;
    let client = AppleClient::new(ClientConfig {
        storefront: session_storefront(&session),
        ..ClientConfig::default()
    })?;

    client.set_credentials(session.credentials());
    client.ensure_token(crate::web_token::DEFAULT_REFRESH_SKEW)?;
    client.set_storefront(&session_storefront(&session));

    let credentials = client.credentials();

    if credentials.developer_token != session.developer_token
        && !credentials.developer_token.is_empty()
    {
        let mut updated = session.clone();

        updated.developer_token = credentials.developer_token;
        updated.expires_at = credentials.expires_at.and_then(|time| {
            time.duration_since(std::time::UNIX_EPOCH)
                .ok()
                .map(|duration| duration.as_secs())
        });
        store.refresh(&session, &updated)?;
    }
    Ok(stream::open_stream(&client, keys, id, None, format, false)?.open_reader())
}

impl PlaysInPlace for AppleMusic {
    fn scheme(&self) -> &SourceId {
        &self.source
    }

    fn title(&self) -> &'static str {
        "Apple Music"
    }

    fn artists(&self) -> SeamResult<Vec<Artist>> {
        Ok(Vec::new())
    }

    fn artist(&self, id: &Id) -> SeamResult<ArtistAlbums> {
        self.ready()
            .map_err(|error| self.seam(ProviderOp::Browse, error))?;

        let resource = self
            .client
            .artist(id.as_str())
            .map_err(|error| self.seam(ProviderOp::Browse, error))?;
        let artist = Self::artist_of(&resource)
            .ok_or_else(|| not_offered(&self.source, ProviderOp::Browse))?;
        let albums = self
            .client
            .artist_albums(id.as_str())
            .map_err(|error| self.seam(ProviderOp::Browse, error))?
            .iter()
            .filter_map(Self::album_of)
            .collect();
        Ok(ArtistAlbums { artist, albums })
    }

    fn album(&self, id: &Id) -> SeamResult<AlbumSongs> {
        self.ready()
            .map_err(|error| self.seam(ProviderOp::Browse, error))?;

        let album = self
            .client
            .album(id.as_str())
            .map_err(|error| self.seam(ProviderOp::Browse, error))?;
        self.album_songs(album)
            .map_err(|error| self.seam(ProviderOp::Browse, error))
    }

    fn search(&self, words: &str) -> SeamResult<Found> {
        self.ready()
            .map_err(|error| self.seam(ProviderOp::Search, error))?;

        let body = self
            .client
            .search(
                words,
                "songs,albums,artists,playlists,stations",
                SEARCH_AT_MOST as u32,
            )
            .map_err(|error| self.seam(ProviderOp::Search, error))?;
        Ok(self.found_from_search(body).explicit_first())
    }

    fn first_page(&self) -> SeamResult<Found> {
        self.ready()
            .map_err(|error| self.seam(ProviderOp::Browse, error))?;

        let (stations, favourites) = std::thread::scope(|scope| {
            let stations = scope.spawn(|| self.stations_offered());
            let favourites = self.favourites();
            (stations.join(), favourites)
        });
        let mut found = favourites?;
        let stations = stations
            .unwrap_or_else(|_| Ok(Vec::new()))
            .unwrap_or_else(|error| {
                tracing::warn!(%error, "Apple Music's stations could not be listed");
                Vec::new()
            });

        found
            .mixes
            .splice(0..0, stations.iter().filter_map(Self::station_as_a_mix));
        Ok(found)
    }

    fn mix(&self, id: &Id) -> SeamResult<MixSongs> {
        if is_a_station(id.as_str()) {
            return self.station_songs(id);
        }
        self.playlist_songs(id, ProviderOp::Browse)
    }

    fn goes_on(&self, named: &Named) -> bool {
        matches!(named, Named::Mix(id) if is_a_station(id.as_str()))
    }

    fn has_a_radio(&self) -> bool {
        true
    }

    fn has_a_home(&self) -> bool {
        true
    }

    fn home(&self) -> SeamResult<Vec<Shelf>> {
        let op = ProviderOp::Browse;

        self.ready().map_err(|error| self.seam(op, error))?;

        let (listen_now, played, rotation) = std::thread::scope(|scope| {
            let played = scope.spawn(|| self.client.recently_played_lists());
            let rotation = scope.spawn(|| self.client.heavy_rotation());
            let listen_now = self.client.listen_now();
            (listen_now, played.join(), rotation.join())
        });
        let joined =
            |read: std::thread::Result<Result<Vec<Value>>>| read.unwrap_or_else(|_| Ok(Vec::new()));

        let mut played = self.history(joined(played), "recently played");
        let mut rotation = self.history(joined(rotation), "heavy rotation");

        let recommended = match listen_now {
            Ok(pages) => home::recommended_on(&pages),

            Err(error) if played.is_empty() && rotation.is_empty() => {
                return Err(self.seam(op, error));
            }

            Err(error) => {
                tracing::warn!(%error, "Apple Music's Listen Now could not be read");
                Vec::new()
            }
        };

        let mut recommended = recommended;

        let mut lists: Vec<&mut [Value]> = recommended
            .iter_mut()
            .map(|shelf| shelf.items.as_mut_slice())
            .collect();

        lists.push(played.as_mut_slice());
        lists.push(rotation.as_mut_slice());
        self.filled_in(&mut lists);

        let apples_own = recommended.iter().position(|shelf| shelf.recently_played);

        if let Some(at) = apples_own
            && played.len() > recommended[at].items.len()
        {
            recommended[at].items = played.clone();
        }

        let shelved: Vec<Option<Shelf>> = recommended
            .iter()
            .map(
                |Recommended {
                     title,
                     reason,
                     items,
                     ..
                 }| {
                    Self::shelf_of(ShelfTitle::Said(title.clone()), reason.clone(), items)
                },
            )
            .collect();

        let mut after_the_played =
            apples_own.map_or(0, |at| shelved[..=at].iter().flatten().count());
        let mut shelves: Vec<Shelf> = shelved.into_iter().flatten().collect();

        if apples_own.is_none() && !home::is_already_shown(&played, &recommended) {
            if let Some(shelf) = Self::shelf_of(ShelfTitle::RecentlyPlayed, None, &played) {
                shelves.insert(0, shelf);
                after_the_played = 1;
            }
        }

        if !home::is_already_shown(&rotation, &recommended)
            && let Some(shelf) = Self::shelf_of(ShelfTitle::HeavyRotation, None, &rotation)
        {
            shelves.insert(after_the_played, shelf);
        }
        Ok(shelves)
    }

    fn radio(&self) -> SeamResult<Listings> {
        let op = ProviderOp::Browse;

        self.ready().map_err(|error| self.seam(op, error))?;

        let stations = self
            .stations_offered()
            .map_err(|error| self.seam(op, error))?;
        let mut radio = Listings::default();

        for station in stations {
            let Some(mix) = Self::station_as_a_mix(&station) else {
                continue;
            };

            match kind_of(&station) {
                Kind::Live => radio.live.push(mix),
                Kind::OfSongs => radio.stations.push(mix),
                Kind::Show => radio.shows.push(mix),
            }
        }
        Ok(radio)
    }

    fn starts_a_station_from(&self, named: &Named) -> bool {
        match named {
            Named::Song(id) => !is_a_station(id.as_str()),
            Named::Artist(_) => true,
            Named::Album(_) | Named::Mix(_) => false,
        }
    }

    fn station_from(&self, named: &Named) -> SeamResult<Mix> {
        let op = ProviderOp::Browse;

        self.ready().map_err(|error| self.seam(op, error))?;

        let station = match named {
            Named::Song(id) if !is_a_station(id.as_str()) => {
                self.client.station_from_a_song(id.as_str())
            }

            Named::Artist(id) => self.client.station_of_an_artist(id.as_str()),

            Named::Song(_) | Named::Album(_) | Named::Mix(_) => {
                return Err(not_offered(&self.source, op));
            }
        }
        .map_err(|error| self.seam(op, error))?;

        Self::station_as_a_mix(&station).ok_or_else(|| not_offered(&self.source, op))
    }

    fn streamed(&self, song: &Id) -> SeamResult<Streamed> {
        if is_a_station(song.as_str()) {
            let op = ProviderOp::Stream;

            self.ready().map_err(|error| self.seam(op, error))?;

            let media_type = Some(STREAMED_AS.to_string());
            let sent =
                radio::open(&self.client, song.as_str()).map_err(|error| self.seam(op, error))?;

            return Ok(match sent {
                Radio::Show(plan) => Streamed::onward(plan.open_reader(), media_type),
                Radio::Live(reader) => Streamed::live(reader, media_type),
            });
        }

        let reader = self
            .open_reader(song.as_str())
            .map_err(|error| self.seam(ProviderOp::Stream, error))?;
        Ok(Streamed::onward(reader, Some(STREAMED_AS.to_string())))
    }

    fn cover(&self, cover: &Id, side: u32) -> SeamResult<Vec<u8>> {
        self.ready()
            .map_err(|error| self.seam(ProviderOp::Cover, error))?;

        let url = self
            .cover_url_for(cover, side)
            .map_err(|error| self.seam(ProviderOp::Cover, error))?
            .ok_or_else(|| not_offered(&self.source, ProviderOp::Cover))?;
        let response = self
            .client
            .http_client()
            .get(url)
            .send()
            .map_err(|error| self.seam(ProviderOp::Cover, error))?;

        if !response.status().is_success() {
            return Err(self.seam(
                ProviderOp::Cover,
                Error::Rejected {
                    status: response.status().as_u16(),
                    body: String::new(),
                },
            ));
        }
        response
            .bytes()
            .map_err(|error| self.seam(ProviderOp::Cover, error))
    }

    fn cover_of(&self, named: &Named) -> SeamResult<Id> {
        let text = match named {
            Named::Song(id) | Named::Mix(id) if is_a_station(id.as_str()) => {
                format!("station:{}", id.as_str())
            }

            Named::Song(id) => format!("song:{}", id.as_str()),
            Named::Album(id) => format!("album:{}", id.as_str()),
            Named::Artist(id) => format!("artist:{}", id.as_str()),
            Named::Mix(id) => format!("playlist:{}", id.as_str()),
        };
        Id::new(&text).ok_or_else(|| not_offered(&self.source, ProviderOp::Cover))
    }

    fn favourites(&self) -> SeamResult<Found> {
        self.ready()
            .map_err(|error| self.seam(ProviderOp::Browse, error))?;

        let songs = match self.client.all_library_songs() {
            Ok(songs) => songs,
            Err(Error::Rejected {
                status: 401 | 403 | 404,
                ..
            }) => Vec::new(),
            Err(error) => return Err(self.seam(ProviderOp::Browse, error)),
        };
        let playlists = match self.client.library_playlists(50) {
            Ok(playlists) => playlists,
            Err(Error::Rejected {
                status: 401 | 403 | 404,
                ..
            }) => Vec::new(),
            Err(error) => return Err(self.seam(ProviderOp::Browse, error)),
        };
        Ok(Found {
            songs: songs.into_iter().filter_map(Self::song_of).collect(),
            mixes: playlists.into_iter().filter_map(Self::mix_of).collect(),
            ..Found::default()
        })
    }

    fn keeps_favourites(&self) -> bool {
        true
    }

    fn keeps_songs(&self) -> bool {
        true
    }

    fn keeps(&self, named: &Named) -> bool {
        !matches!(named, Named::Song(id) | Named::Mix(id) if is_a_station(id.as_str()))
    }

    fn favour(&self, song: &Id, favoured: bool) -> SeamResult<()> {
        self.ready()
            .map_err(|error| self.seam(ProviderOp::Favourite, error))?;
        self.client
            .set_favourite(song.as_str(), favoured)
            .map_err(|error| self.seam(ProviderOp::Favourite, error))
    }

    fn named_by(&self, location: &MediaLocation) -> Option<Named> {
        Named::read(location, &self.source)
    }
}

impl Provider for AppleMusic {
    fn source(&self) -> &SourceId {
        &self.source
    }

    fn find(&self, identity: &Identity) -> SeamResult<Obtained> {
        let linked = Self::linked_id(identity)
            .and_then(|id| Id::new(&id))
            .filter(|id| {
                !identity.finds_gone(&MediaLocation::new(
                    self.source.clone(),
                    format!("track/{}", id.as_str()),
                ))
            });

        if let Some(id) = &linked {
            if let Some(delivery) = self.delivered(id.clone())? {
                return Ok(Obtained::Found(delivery));
            }
        }

        if !identity.may_be_listed() {
            return Ok(Obtained::Nothing);
        }

        self.ready()
            .map_err(|error| self.seam(ProviderOp::Search, error))?;

        for id in self.tracks_for(identity)? {
            if linked.as_ref().is_some_and(|linked| *linked == id) {
                continue;
            }

            if let Some(delivery) = self.delivered(id)? {
                return Ok(Obtained::Found(delivery));
            }
        }
        Ok(Obtained::Nothing)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const ART: &str = "https://is1-ssl.mzstatic.com/image/thumb/Music/{w}x{h}bb.jpg";

    fn shelved(item: Value) -> Shelved {
        AppleMusic::shelved(&item).expect("the item is shelved")
    }

    #[test]
    fn a_library_album_is_shelved_as_its_catalog_album_wearing_the_artwork_listed() {
        let album = shelved(json!({
            "id": "l.abc",
            "type": "library-albums",
            "attributes": {
                "name": "Slow Water",
                "artistName": "Example Band",
                "artwork": { "url": ART },
                "playParams": { "id": "l.abc", "kind": "album", "catalogId": "1440" },
            }
        }));

        let Shelved::Album(album) = album else {
            panic!("an album is shelved as an album");
        };

        assert_eq!(album.id.as_str(), "1440");
        assert_eq!(
            album.cover.as_ref().map(Id::as_str),
            Some(format!("art:{ART}").as_str())
        );
    }

    #[test]
    fn a_station_of_songs_is_a_station_and_a_live_one_a_broadcast_and_one_unplayable_is_left_out() {
        let of_songs = shelved(json!({
            "id": "ra.u-1",
            "type": "stations",
            "attributes": { "name": "Your Station", "playParams": { "format": "tracks" } }
        }));
        let live = shelved(json!({
            "id": "ra.978194965",
            "type": "stations",
            "attributes": {
                "name": "Apple Music 1",
                "isLive": true,
                "playParams": { "format": "stream", "hasDrm": true }
            }
        }));
        let unplayable = json!({
            "id": "ra.2",
            "type": "stations",
            "attributes": { "name": "Linked", "playParams": { "format": "stream" } }
        });

        assert!(matches!(of_songs, Shelved::Station { .. }));
        assert!(matches!(live, Shelved::Broadcast { .. }));
        assert!(AppleMusic::shelved(&unplayable).is_none());
    }

    #[test]
    fn a_personal_mix_is_a_mix_wearing_its_artwork_and_a_music_video_is_left_out() {
        let mix = shelved(json!({
            "id": "pl.pm-94",
            "type": "playlists",
            "attributes": { "name": "Favourites Mix", "artwork": { "url": ART } }
        }));
        let video = json!({ "id": "1", "type": "music-videos", "attributes": { "name": "Clip" } });

        let Shelved::Mix { mix, cover } = mix else {
            panic!("a playlist is shelved as a mix");
        };

        assert_eq!(mix.name, "Favourites Mix");
        assert!(cover.is_some());
        assert!(AppleMusic::shelved(&video).is_none());
    }

    #[test]
    fn only_apples_artwork_host_over_https_is_fetched() {
        assert!(is_apples_artwork(ART));
        assert!(!is_apples_artwork("http://is1-ssl.mzstatic.com/a.jpg"));
        assert!(!is_apples_artwork("https://mzstatic.com.example.org/a.jpg"));
        assert!(!is_apples_artwork(
            "https://user@is1-ssl.mzstatic.com/a.jpg"
        ));
        assert!(!is_apples_artwork("https://127.0.0.1/a.jpg"));
    }
}
