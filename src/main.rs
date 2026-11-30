use clap::Parser;
use mp4ameta::{Img, Tag};
use serde::Deserialize;
use std::collections::HashMap;
use std::error::Error;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
#[derive(Parser, Debug)]
struct Args {
    id: i64,
    path: PathBuf,
}
#[derive(Deserialize)]
struct TrackResult {
    results: Vec<ApiItem>,
}
#[derive(Debug, Deserialize)]
struct Lyrics {
    lyrics: String,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Track {
    artist_name: String,
    collection_id: u64,
    collection_artist_name: Option<String>,
    collection_name: String,
    track_name: String,
    primary_genre_name: String,
    release_date: String,
    track_explicitness: String,
    track_number: u16,
    track_count: u16,
    disc_number: u16,
    disc_count: u16,
    artwork_url_100: String,
}
#[derive(Deserialize)]
#[serde(
    tag = "wrapperType",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum ApiItem {
    Track(Track),
    Collection { artist_name: String },
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = Args::parse();
    let path = args.path;
    let song_id = args.id;
    let (res, artist) = get_song_metadata(song_id)?;
    if path.extension() == Some(OsStr::new("m4a"))
        && let Some(ApiItem::Track(track)) = res.first()
    {
        return set_atributes(&path, track, artist);
    } else if path.is_dir()
        && let Some(ApiItem::Collection { .. }) = res.first()
    {
        let track_lookup: HashMap<String, Track> = res
            .into_iter()
            .filter_map(|item| match item {
                ApiItem::Track(track) => Some((track.track_name.clone(), track)),
                ApiItem::Collection { .. } => None,
            })
            .collect();
        let path = path.display();
        for entry in glob::glob(&format!("{path}/*.m4a"))? {
            let path = entry?;
            let tag = Tag::read_from_path(&path)?;
            if let Some(song) = tag
                .title()
                .or_else(|| path.file_stem()?.to_str())
                .and_then(|name| track_lookup.get(name))
            {
                set_atributes(&path, song, artist.clone())?;
            } else {
                println!("Song id {} not found in album ", song_id);
            }
        }
    } else {
        return Err("Enter song id with .m4a file path, or directory with album ID".into());
    }
    Ok(())
}

fn get_song_metadata(id: i64) -> Result<(Vec<ApiItem>, String), Box<dyn Error>> {
    let res: TrackResult = reqwest::blocking::get(format!(
        "https://itunes.apple.com/lookup?id={id}&entity=song"
    ))?
    .json()?;
    let album_artist = match res.results.first().ok_or("No matching song/album")? {
        ApiItem::Collection { artist_name } => artist_name.clone(),
        ApiItem::Track(track) => match &track.collection_artist_name {
            Some(name) => name.clone(),
            None => {
                let album: TrackResult = reqwest::blocking::get(format!(
                    "https://itunes.apple.com/lookup?id={}",
                    track.collection_id
                ))?
                .error_for_status()?
                .json()?;
                match album.results.into_iter().next() {
                    Some(ApiItem::Collection { artist_name }) => artist_name,
                    _ => return Err("No matching album for track".into()),
                }
            }
        },
    };
    Ok((res.results, album_artist))
}

fn set_atributes(path: &Path, song: &Track, album_artist: String) -> Result<(), Box<dyn Error>> {
    let mut tag = Tag::read_from_path(path)?;
    tag.set_title(&song.track_name);
    tag.set_artist(&song.artist_name);
    tag.set_album(&song.collection_name);
    tag.set_album_artist(album_artist);
    tag.set_genre(&song.primary_genre_name);
    tag.set_year(&song.release_date);
    tag.set_track_number(song.track_number);
    tag.set_total_tracks(song.track_count);
    tag.set_disc_number(song.disc_number);
    tag.set_total_discs(song.disc_count);
    let artwork = reqwest::blocking::get(
        song.artwork_url_100
            .replace("100x100bb.jpg", "3000x3000bb.jpg"),
    )?
    .bytes()?;
    tag.set_artwork(Img::jpeg(artwork.to_vec()));
    if &song.track_explicitness == "explicit" {
        tag.set_advisory_rating(mp4ameta::AdvisoryRating::Explicit);
    }
    let artist_name = &song.artist_name;
    let normal_artist: String = artist_name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || c.is_ascii_whitespace())
        .collect();
    let song_name = &song.track_name;
    let normal_track: String = song_name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || c.is_ascii_whitespace())
        .collect();
    if let Ok(lyrics) = reqwest::blocking::get(format!(
        "https://api.lyrics.ovh/v1/{normal_artist}/{normal_track}/"
    ))?
    .json::<Lyrics>()
    {
        tag.set_lyrics(lyrics.lyrics);
    } else {
        println!("Lyrics unavaiable for {}", song.track_name);
    }
    tag.write_to_path(path)?;
    Ok(())
}
