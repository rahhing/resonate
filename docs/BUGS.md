# Bugs

Defects: shipped behaviour that is wrong, lossy, unsafe or slower than it claims. Format and
ordering are in [ROADMAP.md](ROADMAP.md).

## Library

- [S · 0.28.0] A cue sheet retagged, a cue sheet rewritten for a renamed file and a playlist exported over
  an existing one are renamed into place whatever the file there was (`staged_into` in
  `resonate-library`'s `sheeted.rs` and `sheet.rs`, `staged_over` in `organise.rs`): another hard link
  keeps the old text, a read-only file in a writable folder is replaced, and the answer of
  `carries_what_the_file_did` is dropped, so attributes that would not carry are lost. `placed_over` in
  `recompress.rs` checks the links and the attributes; hold the three to what `library.md` promises of a
  write, with a test of each case
- [M · 0.28.0] A listen is dropped from an imported history where a song since deleted was heard in the same
  second: `holder_of` (`traded.rs`) takes any row of `unheld_listens` at that second and origin for the
  listen being brought in, since the row names no recording to compare. Import a history with two songs
  in one second and only the first held, delete the first, add the second and import again: the second's
  listen is counted as already held. The row needs the recording kept (a migration), so that the second
  song takes the derived origin two held songs already take

## Playback

- [S · 0.28.0] Ending a listening test while the switch back is still owed leaves the other arm playing:
  `end_the_audition` (`auditioning.rs`) calls `hear_the_arm`, which answers `Ok` for a switch put off (a
  gapless boundary waiting, a splice under way, no room in the ring), then `forget_the_audition` clears
  `switch_owed`. For the resampler's quality or phase and the dither, `renders_alike` sees no difference,
  so nothing renders again until the next song; for restoration the stream is rebound with a gap
- [S · 0.28.0] A fade to silence can end on a false underrun: taking `1 / over` away `over` times leaves about
  3e-15 at 480 frames (10 ms at 48 kHz; 882, 1764 and 1920 leave one too, 441 and 960 do not), so
  `RingConsumer::pulled` does not see silence, and a callback longer than what was left of the fade falls
  through to `RtFault::Underrun`. A nudge still counts as playing, so the underrun is counted and told;
  the fade also takes one callback more to go quiet
- [S · 0.28.0] A listening test that fails to begin stays begun: `begin_the_audition` sets the arm, the held
  speed and `auditioning` before `rebind_where_it_stands`, and puts none of them back when it fails
- [S · 0.28.0] Three of `resonate-codec`'s `encoded::` tests fail with ffmpeg 8.1.4 and are not in the quick
  suite: a seek to the start of an Opus song in Matroska lands on frame 720
  (`a_seek_into_the_first_moments_of_opus_in_matroska_hears_what_decoding_from_the_start_hears`), one
  to frame 22050 lands on 22271 (`a_matroska_segment_declares_the_length_its_track_does_not`), and an
  encode names no bitrate profile (`every_encoder_the_workspace_claims_is_recognised_by_the_probe`).
  Find whether the files or the reading of them changed

## Providers

- [M · 0.28.0] The Apple Music client follows up to ten redirects to any host (`max_redirects(10)` in
  `crates/providers/apple-music/src/shim.rs`), where every other provider follows one only within the
  origin it asked (`followed` in `resonate-fetch`). ureq drops the `Cookie` header on the way, but the
  account's own headers (`media-user-token` and the Store's) may travel to wherever an answer points.
  A station's licence is asked the same way: `WebKeys` (`web_keys.rs`) posts the developer and user tokens
  to whatever address the play answer names, its host and scheme unchecked. Hold a redirect, a licence and
  a certificate to `https` on Apple's own hosts, and check a whole sign-in, a search, a song and a station
  against a real account, since the Store moves an account between its own hosts
- [S · 0.28.0] An Apple Music developer token refused before its time is fetched again on every call:
  `AppleClient::request` signs in anew on a `401` but the new token is never stored, and `ready`
  (`provider.rs`) puts the stored one back before the next call, so each costs a refusal, the web page and
  its script. A sign-in that could not get the token saves `pending` with no expiry, which
  `Credentials::needs_refresh` reads as good for ever, and lands in the same loop
- [S · 0.28.0] An interrupted Apple Music sign-in can leave it broken for good: `write_profile` and
  `load_or_create_identity` (`auth/provision.rs`) write `auth_device.json`, `store_device.json` and
  `identity.json` in place, and `ensure_device_state` asks only whether each exists, so one cut short is
  never made again. Stage them as `SessionStore::written` does, and make an unreadable one again
- [S · 0.28.0] A password sign-in to Apple Music never falls back on the Store session it kept:
  `begin_password_sign_in` (`login.rs`) reads `session.json`, where the desktop and the phones save to
  `default_session_path`, `apple-music-session.json`; only the tests write the first name
- [S · 0.28.0] An Apple Music segment is taken as whole unchecked (`fetch.rs`): a `200` answering a `Range` or a
  `206` of another length is used as the piece asked for, a byte range with no offset is read from 0
  rather than after the one before it, and a length of 0 or one that does not parse underflows in
  `get_range`
- [S · 0.28.0] The Apple Music client waits 0.4, 0.8 and 1.6 s after a `429` whatever `Retry-After` asks
  (`AppleClient::request`, and `get` in `fetch.rs`), where the other providers wait as long as they are told
- [S · 0.28.0] An Apple Music album link with no `?i=` among a song's links is taken for the song:
  `linked_id` (`provider.rs`) answers the album's id, so `find` offers a stream that cannot open and never
  searches
- [S · 0.28.0] A YouTube Music song played in place stops where its address lapses with a `410` mid-song:
  `Lapsing` asks for a new address on `403` and `410` when it opens, but while reading sees only
  `PermissionDenied`, and `Unfetched::into_io` (`resonate-fetch`) makes `410` a `ConnectionAborted`. The
  tests serve `403` alone

## Phones

- [M · 0.28.0] Playing a station can hold up pause, stop and skip behind the network on both phones:
  `play_station` (`radio.rs`) asks the service for more songs, blocking, when the last song listed is the
  one pressed (`ask_ahead`) or none was given, and both phones call it on the lane every transport press
  waits in. Headphones pulled out meanwhile go on playing through the speaker, and Android's `access` lock
  stops the snapshots too. Ask before entering the lane and load inside it; Android also offers *Play* on
  an empty station, which iOS does not
- [S · 0.28.0] Android lets go of the audio focus while another zone plays: `handleSetPlayWhenReady(false)` and
  `handleStop` (`RustMediaPlayer.kt`) pause the zone shown and abandon the focus whatever the others do,
  and `ZonesHeard.soundBegan` never asks again since something sounded throughout, so a call or another
  player no longer pauses the zone left playing
- [S · 0.28.0] *Erase all data* on iOS does not wait for a scan under way: `eraseEverything` (`Library.swift`)
  cancels `scanTask` and goes on, so the song being scanned can still be written while the catalog is shut
  and the files are deleted
- [S · 0.28.0] A station that runs low while the phone is offline, or whose refill fails, is not asked again
  until the next song: `owes` (`radio.rs`) notes the song as asked for before `follow_the_station` looks
  whether the network is on, so the last song ends the station though the connection came back during it
- [S · 0.28.0] An Android build after a change to a catalog's words or the fresh schema alone packs the old
  library: `RustBuild`'s inputs (`android/app/build.gradle.kts`) name `.rs`, `Cargo.toml` and
  `uniffi.toml`, not the `.ftl`, the `.sql` or the other files the crates include, so Gradle holds the
  task up to date
- [S · 0.28.0] `A11ySweepTest` has passed on an empty library alone: with songs held it fails on Android's Home
  over cards whose touch targets are under the minimum. The ranked providers page is left out of the
  sweep since the check flags touch targets at the tab bar
- [M · 0.28.0] A status or a failure said while any Android sheet but the queue's is open is hidden behind it
  until the sheet closes: each `ModalBottomSheet` is a window above the shell's banners and none but
  `QueueSheetBody` draws `StatusNotice` (`SongSheet`, `TagEditorSheet`, `SharingSheet`, `ZonesSheet`
  and a dozen more)

## Window

- [S · 0.28.0] *Mix suggestions into the queue* checks the wrong queue when the zone shown changes while it
  looks: `mix_suggestions_into_queue` (`explore.rs`) compares the revision and mints the ids against the
  zone now shown, then inserts into the one it began on, so the songs are dropped or land in a queue that
  has moved, with ids it may already hold. Read both through the zone acted on
- [S · 0.28.0] The Queue pane shows another zone's length where the two queues stand at the same revision:
  `another_zone_shown` (`views/queue.rs`) forgets the names but not `length`, whose key names no zone
- [S · 0.28.0] *Refresh* on an opened Explore playlist does nothing until Home is shown again: only the shelf
  calls `read_explore_playlists`, and an open playlist is drawn in its place. Asking from the button alone
  would close the playlist, since `opened_explore_playlist` leaves when the page is being read
- [S · 0.28.0] The keys on Home walk past the last card drawn when a suggestion shelf is hidden: `reachable`
  (`landing.rs`) counts every suggestion, `offered_in_shelf_order` only those on a shelf shown
- [S · 0.28.0] Turning a suggestion source on or off loses the order an older file chose: the pane writes
  `suggestions-off` alone, after which the retired `suggestion-algorithm` is read for neither key and is
  left in the file, since `became_key` (`config/reading.rs`) ties it to `suggestion-order` only

## Sync and sharing

- [S · 0.28.0] An edit to a shared playlist can wait until another is made: `look` (`shared/service.rs`) notes
  the catalog's revision before reading the lists, so one that fails on the way (a busy catalog, a store
  that would not write) is logged and not tried again until something else moves the revision
- [S · 0.28.0] A device whose transfers are off still sends its whole list of songs over a connection already
  open: `ToPeer::Holdings` (`peer.rs`) is the one catalog listing answered without asking
  `transfers_allowed`, so a phone gone onto mobile data pays for it
- [S · 0.28.0] A device dials whatever address a punch names: `punched_candidates` (`service.rs`) refuses only an
  unspecified one, where a party's punch also refuses multicast, broadcast, reserved and port 0
  (`may_be_dialled` in `party/punch.rs`), so a server's answer can name another device's relay address

## Server

- [S · 0.28.0] A client of the hifi gateway that stops reading holds its seat for good: `reply` (`gateway.rs`)
  writes and shuts down with no time limit, where a file's chunks get 60 s (`written`), so 64 stalled
  searches from someone holding a credential turn every other listener away

## Analysis

- [M · 0.28.0] A song decoded from HE-AAC and then resampled to another rate is not told as lossy: the
  half-rate grid (`HalfRateAac`) is weighed at the file's own rate alone, never on a rate it is
  brought back to, which kept a study's cost where it was

## Later: Equaliser

- [M] *Fit the preamp* can leave the preamp at unity when a long correction tail raises a peak
  above full scale. A matched noise burst at −1.65 dBTP before correction reached +3.40 dBTP
  through a unity direct tap and a quiet, two-second diffuse tail starting 0.25 s later.
  The bound gave −0.41 dBTP, a 3.81 dB shortfall. Tail-only and whole-response binary bursts
  exceeded the bound by 11.11 and 13.74 dB through the bench's ten-second room with its smile curve.
  Pricing the late response by its whole-signal L1 covered the bursts but raised the twelve
  ten-second room bounds by 18.97–32.64 dB and put a tone 32.20 dB below its bound. Find a tighter
  transient price that the kept song figures can support, or determine what the study needs to
  keep to support one (`eq.md`)

## Later: Lossy restoration

- [M] Lossy restoration leaves a cut far under the encoder's declared lowpass unrestored,
  taking it for the master's own top (`audio.md`): LAME V5 at 13.8 kHz under 17, libvorbis q6 at 18.9
  and 19.1 kHz under 22 and q9 at 19.6 and 20.2 kHz under 22, so a VBR or Vorbis cut that comes and
  goes with the music is lost; telling a varying cut from a master's steady one would bring them back (the
  cues already tried are in `audio.md`); the corpus test fails for libvorbis q6 on a corpus where it
  cuts half the encodes
- [S] A master's lowpass within 600 Hz of LAME's declared one is still read as the
  encoder's wall and extended (20.06 kHz under 320 kbit/s' 20.5, 13.1 dB over the original): LAME's
  own walls lie there too, so its position cannot tell them apart; ffmpeg's AAC at 256 kbit/s still
  finds a rare wall where the encoder kept the top, 9 dB over
