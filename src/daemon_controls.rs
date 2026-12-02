use crate::{
    browser_interface::*,
    commands::{MediaType, PlayerCommand},
};
use thirtyfour::WebDriver;

pub fn format_time(time_ms: u32) -> String {
    let tot_secs = time_ms / 1000;
    let seconds = tot_secs % 60;
    let minutes = tot_secs / 60;
    let hours = tot_secs / 3600;

    if hours > 0 {
        format!("{:02}:{:02}", minutes, seconds)
    } else {
        format!("{}:{:02}:{:02}", hours, minutes, seconds)
    }
}

impl PlayerCommand {
    pub async fn execute_daemon(
        self,
        driver: &WebDriver,
    ) -> Result<(Vec<u8>, bool /* requires persistent connection */), String> {
        match self {
            //WORKING
            PlayerCommand::Search(search_args) => {
                let search_res = search_args.resolve_search(driver).await?;
                let mut res_vec: Vec<String> = Vec::with_capacity(search_res.len());
                for res in search_res {
                    let to_push_res = match res {
                        SearchResult::Track(track) => {
                            if track.id.is_none() {
                                return Ok(("No track id".as_bytes().to_vec(), false));
                            } else {
                                track.id.clone().unwrap()
                            };

                            track.pretty_display()
                        }
                        SearchResult::Playlist(playlist) => {
                            if playlist.id.is_none() {
                                return Ok(("No Playlist id".as_bytes().to_vec(), false));
                            } else {
                                playlist.id.clone().unwrap()
                            };

                            playlist.pretty_display()
                        }
                        SearchResult::Album(album) => {
                            if album.id.is_none() {
                                return Ok(("No Album id".as_bytes().to_vec(), false));
                            } else {
                                album.id.clone().unwrap()
                            };

                            album.pretty_display()
                        }
                        SearchResult::Artist(artist) => {
                            if artist.id.is_none() {
                                return Ok(("No Artist id".as_bytes().to_vec(), false));
                            } else {
                                artist.id.clone().unwrap()
                            };

                            artist.pretty_display()
                        }
                    };
                    res_vec.push(to_push_res);
                }
                Ok((res_vec.join("\n").as_bytes().to_vec(), false))
            }
            //WORKING
            PlayerCommand::Current => {
                if let Some(track) = driver.get_current_track().await? {
                    let title: String = if let Some(t) = track.title {
                        t
                    } else {
                        "Unkown Title".to_string()
                    };
                    let artist: String = if let Some(a) = track.artist {
                        a
                    } else {
                        "Unkown Artist".to_string()
                    };
                    let album: String = if let Some(a) = track.album {
                        a
                    } else {
                        "Unkown Album".to_string()
                    };
                    let duration: String = if let Some(d) = track.duration_ms {
                        format_time(d)
                    } else {
                        "Unkown Duration".to_string()
                    };
                    let id: String = if let Some(i) = track.id {
                        i
                    } else {
                        "Unkown Duration".to_string()
                    };
                    return Ok((
                        format!(
                            "{} - (id: {})\n\r{} | {} ({})",
                            title, id, artist, album, duration
                        )
                        .as_bytes()
                        .to_vec(),
                        false,
                    ));
                }

                Ok(("No Track playing".to_string().as_bytes().to_vec(), false))
            }
            //WORKING
            PlayerCommand::SetQueue(search_args) => {
                let is_library = search_args.is_target_library;
                let mut search_res = search_args.resolve_search(driver).await?;
                let (res_type, id) = match search_res.remove(0) {
                    SearchResult::Album(album) => {
                        if album.id.is_none() {
                            return Ok(("No Track found".as_bytes().to_vec(), false));
                        }
                        (MediaType::Album, album.id)
                    }
                    SearchResult::Artist(artist) => {
                        if artist.id.is_none() {
                            return Ok(("No Track found".as_bytes().to_vec(), false));
                        }
                        (MediaType::Artist, artist.id)
                    }
                    SearchResult::Playlist(playlist) => {
                        if playlist.id.is_none() {
                            return Ok(("No Track found".as_bytes().to_vec(), false));
                        }
                        (MediaType::Playlist, playlist.id)
                    }
                    SearchResult::Track(track) => {
                        if track.id.is_none() {
                            return Ok(("No Track found".as_bytes().to_vec(), false));
                        }
                        (MediaType::Song, track.id)
                    }
                };
                let id = driver
                    .set_queue(&res_type, &id.unwrap(), is_library)
                    .await
                    .map_err(|e| e.to_string())?;

                driver.play().await?;

                Ok((format!("Playing: {}", id).as_bytes().to_vec(), false))
            }
            //WORKING
            PlayerCommand::PlayStop => {
                let script = r#"
                const mk = MusicKit.getInstance();
                return mk ? (mk.isPlaying || mk.playbackState === 2) : false;
            "#;

                let eval_result = driver
                    .execute(script, vec![])
                    .await
                    .map_err(|e| e.to_string())?;

                // Extracts the boolean from the returned JSON payload
                let is_playing = eval_result.json().as_bool().unwrap_or(false);

                if is_playing {
                    if let Err(e) = driver.pause().await {
                        return Err(e.to_string());
                    };

                    Ok(("Pause".to_string().as_bytes().to_vec(), false))
                } else {
                    if let Err(e) = driver.play().await {
                        return Err(e.to_string());
                    };

                    Ok(("Play".to_string().as_bytes().to_vec(), false))
                }
            }
            //WORKING
            PlayerCommand::NextTrack => {
                if let Err(e) = driver.next_track().await {
                    return Err(e.to_string());
                }

                Ok(("Next Track".to_string().as_bytes().to_vec(), false))
            }
            //WORKING
            PlayerCommand::PrevTrack => {
                if let Err(e) = driver.previous_track().await {
                    return Err(e.to_string());
                }

                Ok(("Previous Track".to_string().as_bytes().to_vec(), false))
            }
            //WORKING
            PlayerCommand::ShuffleToggle => {
                let mode = driver.shuffle_toggle().await.map_err(|e| e.to_string())?;

                if mode == 1 {
                    return Ok(("Shuffling On".to_string().as_bytes().to_vec(), false));
                }
                Ok(("Shuffling Off".to_string().as_bytes().to_vec(), false))
            }
            //WORKING
            PlayerCommand::RmQueue(index) => match index {
                None => {
                    driver.clear_queue().await?;
                    Ok(("Queue Cleared".to_string().as_bytes().to_vec(), false))
                }
                Some(i) => {
                    driver.remove_queue(i).await?;
                    Ok((
                        format!("Remove item at index: {}", i).as_bytes().to_vec(),
                        false,
                    ))
                }
            },
            //WORKING
            PlayerCommand::ListQueueTracks(limit) => {
                let queue = driver.list_queue().await?;
                let mut formatted_str: String = String::new();
                let tracks = match limit {
                    Some(l) => queue.into_iter().take(l as usize).collect::<Vec<Track>>(),
                    None => queue,
                };
                for (i, track) in tracks.iter().enumerate() {
                    formatted_str.push_str(&format!("{}\t{}\n", i, track.pretty_display()));
                }
                Ok((formatted_str.as_bytes().to_vec(), false))
            }
            //WORKING
            PlayerCommand::Volume(val) => {
                if let Some(v) = val
                    && v > 100
                {
                    return Err("Value must be between 0 - 100".to_string());
                }

                let volume = driver.volume(val).await?;

                if val.is_some() {
                    Ok((
                        format!("Volume set to: {}", volume).as_bytes().to_vec(),
                        false,
                    ))
                } else {
                    Ok((format!("Volume: {}", volume).as_bytes().to_vec(), false))
                }
            }
            //WORKING
            PlayerCommand::DisplaModeDaemon => Ok((vec![0u8; 1], true)),
            //WORKING
            PlayerCommand::GetNextTrackMeta => {
                let track_queue = driver.list_queue().await?;

                let track = track_queue.get(1);

                if track.is_none() {
                    return Ok((vec![0u8], false));
                }

                let bytes = wincode::serialize(&track)
                    .map_err(|e| format!("Failed serializing track data: {}", e))?;

                Ok((bytes, false))
            }
            //WORKING
            PlayerCommand::QueueAdd {
                search: search_args,
                is_next,
            } => {
                let mut search_res = driver
                    .search(
                        &search_args.target,
                        search_args.search_type,
                        search_args.is_target_library,
                        search_args.limit.unwrap_or(1),
                    )
                    .await?;
                match search_res.remove(0) {
                    SearchResult::Album(item) => {
                        let id = match item.id {
                            Some(id) => id,
                            None => return Err("Cannot get results id".to_string()),
                        };
                        driver.queue(&MediaType::Album, &id, is_next).await?;

                        Ok((format!("Added to queue: {}", id).as_bytes().to_vec(), false))
                    }
                    SearchResult::Playlist(item) => {
                        let id = match item.id {
                            Some(id) => id,
                            None => return Err("Cannot get results id".to_string()),
                        };
                        driver.queue(&MediaType::Playlist, &id, is_next).await?;

                        Ok((format!("Added to queue: {}", id).as_bytes().to_vec(), false))
                    }
                    SearchResult::Track(item) => {
                        let id = match item.id {
                            Some(id) => id,
                            None => return Err("Cannot get results id".to_string()),
                        };
                        driver.queue(&MediaType::Song, &id, is_next).await?;

                        Ok((format!("Added to queue: {}", id).as_bytes().to_vec(), false))
                    }
                    SearchResult::Artist(_) => Err("Cannot queue an artist".to_string()),
                }
            }
            //WORKING
            PlayerCommand::AutoPlayToggle => {
                let res = driver.autoplay_toggle().await?;
                if res {
                    Ok(("Autoplay On".as_bytes().to_vec(), false))
                } else {
                    Ok(("Autoplay Off".as_bytes().to_vec(), false))
                }
            }
            //WORKING
            PlayerCommand::MkPlaylist { name, desc } => {
                let id_res = driver.create_pl(&name, &desc).await?;
                Ok((
                    format!("PLaylist created successfully id: {}", id_res)
                        .as_bytes()
                        .to_vec(),
                    false,
                ))
            }
            //WORKING
            PlayerCommand::MvToPlaylist {
                track_target,
                is_track_target_current,
                playlist_target,
                is_playlist_target_fav,
            } => {
                let track_id: String = match (track_target, is_track_target_current) {
                    (Some(t), false) => {
                        let mut res = driver.search(&t, vec![MediaType::Song], false, 1).await?;
                        match res.remove(0) {
                            SearchResult::Track(t) => {
                                if let Some(id) = t.id {
                                    id
                                } else {
                                    return Err("Cant get tracks id".to_string());
                                }
                            }
                            _ => {
                                return Err(
                                    "Search results type isnt supported in playlist".to_string()
                                );
                            }
                        }
                    }
                    (None, true) => {
                        let current = driver.get_current_track().await?;
                        if let Some(t) = current {
                            if let Some(id) = t.id {
                                id
                            } else {
                                return Err("Cant get tracks id".to_string());
                            }
                        } else {
                            return Err("No track playing".to_string());
                        }
                    }
                    (None, false) => return Err("Either current track or query".to_string()),
                    (Some(_), true) => return Err("Either current track or query".to_string()),
                };

                if is_playlist_target_fav {
                    return Ok((
                        driver.add_to_fav(&track_id).await?.as_bytes().to_vec(),
                        false,
                    ));
                }

                let playlist_id: String = if let Some(t) = playlist_target {
                    let mut res = driver
                        .search(&t, vec![MediaType::Playlist], true, 1)
                        .await?;

                    match res.remove(0) {
                        SearchResult::Playlist(t) => {
                            if let Some(id) = t.id {
                                id
                            } else {
                                return Err("Cant get playlist id".to_string());
                            }
                        }
                        _ => {
                            return Err(
                                "Search results type isnt supported in playlist".to_string()
                            );
                        }
                    }
                } else {
                    return Err("Either Favorite playlist or playlist query".to_string());
                };

                Ok((
                    driver
                        .add_to_pl(&track_id, &playlist_id)
                        .await?
                        .as_bytes()
                        .to_vec(),
                    false,
                ))
            }

            //WORKING
            PlayerCommand::RmPlaylist(query) => {
                let mut res = driver
                    .search(&query, vec![MediaType::Playlist], true, 1)
                    .await?;
                let pl_id = match res.remove(0) {
                    SearchResult::Playlist(p) => {
                        if let Some(id) = p.id {
                            id
                        } else {
                            return Err("Could not get playlist id".to_string());
                        }
                    }
                    _ => return Err("Search returned a non supported type".to_string()),
                };
                Ok((driver.delete_pl(&pl_id).await?.as_bytes().to_vec(), false))
            }

            PlayerCommand::RmFromPlaylist {
                track_target_search,
                playlist_target_search,
            } => {
                let mut res_track = driver
                    .search(&track_target_search, vec![MediaType::Song], true, 1)
                    .await?;
                let track_id = match res_track.remove(0) {
                    SearchResult::Track(p) => {
                        if let Some(id) = p.id {
                            id
                        } else {
                            return Err("Could not get track id".to_string());
                        }
                    }
                    _ => return Err("Search returned a non supported type".to_string()),
                };

                let mut res_pl = driver
                    .search(&playlist_target_search, vec![MediaType::Playlist], true, 1)
                    .await?;
                let pl_id = match res_pl.remove(0) {
                    SearchResult::Playlist(p) => {
                        if let Some(id) = p.id {
                            id
                        } else {
                            return Err("Could not get playlist id".to_string());
                        }
                    }
                    _ => return Err("Search returned a non supported type".to_string()),
                };

                Ok((
                    driver
                        .rm_from_pl(&track_id, &pl_id)
                        .await?
                        .as_bytes()
                        .to_vec(),
                    false,
                ))
            }
        }
    }
}
