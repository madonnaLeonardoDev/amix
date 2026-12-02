use crate::browser_interface::Track;
use crate::commands::PlayerCommand;
use crate::daemon::DaemonResponse;
use crate::daemon_persistent::DaemonCommands;
use crate::lyrics::{LyricLine, get_current_lyrics, request_lyric};
use crate::paths::DAEMON_SOCKET_PATH;
use crossterm::{ExecutableCommand, cursor, terminal};
use std::io::{Write, stdout};
use std::os::unix::io::AsRawFd;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::sync::mpsc;
use tokio::time::{Duration, interval};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone)]
struct Display {
    track: Track,
    artwork_img: Option<image::DynamicImage>,
    lyrics: Option<Vec<LyricLine>>,
}
impl Display {
    async fn update_track(&mut self, stream: &mut UnixStream) -> Result<(), String> {
        let request = wincode::serialize(&DaemonCommands::GetCurrentTrackMeta)
            .map_err(|e| format!("Failed serializing internal Command: {}", e))?;
        let len_prefix = (request.len() as u32).to_le_bytes();

        if let Err(e) = stream.write_all(&len_prefix).await {
            return Err(format!("Could not write to stream length prefix: {}", e));
        }
        if let Err(e) = stream.write_all(&request).await {
            return Err(format!("Could not write to stream payload: {}", e));
        }
        let mut len_buf = [0u8; 4];
        if let Err(e) = stream.read_exact(&mut len_buf).await {
            return Err(format!("Error reading len buf: {}", e));
        }
        let len = u32::from_le_bytes(len_buf) as usize;

        let mut buf = vec![0u8; len];
        if let Err(e) = stream.read_exact(&mut buf).await {
            return Err(format!("Error reading payload buf: {}", e));
        }

        let d_res: Vec<u8> = match DaemonResponse::get_res(buf)? {
            DaemonResponse::Error(e) => return Err(String::from_utf8(e).unwrap()),
            DaemonResponse::Success(s) => s,
        };

        let track: Option<Track> = wincode::deserialize(&d_res).map_err(|e| e.to_string())?;

        if let Some(t) = track {
            self.track = t;
        }
        Ok(())
    }

    async fn load_current(stream: &mut UnixStream) -> Result<Option<Self>, String> {
        let request = wincode::serialize(&DaemonCommands::GetCurrentTrackMeta)
            .map_err(|e| format!("Failed serializing internal Command: {}", e))?;
        let len_prefix = (request.len() as u32).to_le_bytes();

        stream
            .write_all(&len_prefix)
            .await
            .map_err(|e| e.to_string())?;
        stream
            .write_all(&request)
            .await
            .map_err(|e| e.to_string())?;

        let mut len_buf = [0u8; 4];
        stream
            .read_exact(&mut len_buf)
            .await
            .map_err(|e| e.to_string())?;
        let len = u32::from_le_bytes(len_buf) as usize;

        let mut buf = vec![0u8; len];
        stream
            .read_exact(&mut buf)
            .await
            .map_err(|e| e.to_string())?;

        let d_res: Vec<u8> = match DaemonResponse::get_res(buf)? {
            DaemonResponse::Error(e) => return Err(String::from_utf8(e).unwrap()),
            DaemonResponse::Success(s) => s,
        };

        let track: Option<Track> = wincode::deserialize(&d_res)
            .map_err(|e| format!("Failed Deserializing Track: {}", e))?;

        if let Some(track) = track {
            // Fetch artwork and lyrics concurrently
            let art_fut = async {
                if let Some(a) = track.artwork.as_ref() {
                    let w = if a.width == 0 { 600 } else { a.width };
                    let h = if a.height == 0 { 600 } else { a.height };
                    fetch_artwork(&a.url, w, h).await.ok()
                } else {
                    None
                }
            };

            let lyric_fut = async { request_lyric(&track).await.ok().flatten() };

            let (artwork_b, lyrics) = tokio::join!(art_fut, lyric_fut);

            let artwork_img: Option<image::DynamicImage> = match artwork_b {
                Some(img) => {
                    tokio::task::spawn_blocking(move || image::load_from_memory(&img).ok())
                        .await
                        .ok()
                        .flatten()
                }
                None => None,
            };
            return Ok(Some(Self {
                track,
                artwork_img,
                lyrics,
            }));
        }
        Ok(None)
    }

    async fn load_next() -> Result<Option<Self>, String> {
        // Independent connection so it never blocks or locks the main UI stream
        let mut s = UnixStream::connect(DAEMON_SOCKET_PATH.as_path())
            .await
            .map_err(|e| format!("Daemon connection failed: {}", e))?;

        let request = wincode::serialize(&PlayerCommand::GetNextTrackMeta)
            .map_err(|e| format!("Failed serializing internal Command: {}", e))?;
        let len_prefix = (request.len() as u32).to_le_bytes();

        s.write_all(&len_prefix).await.map_err(|e| e.to_string())?;
        s.write_all(&request).await.map_err(|e| e.to_string())?;

        let mut len_buf = [0u8; 4];
        s.read_exact(&mut len_buf)
            .await
            .map_err(|e| e.to_string())?;
        let len = u32::from_le_bytes(len_buf) as usize;

        let mut buf = vec![0u8; len];
        s.read_exact(&mut buf).await.map_err(|e| e.to_string())?;

        let d_res: Vec<u8> = match DaemonResponse::get_res(buf)? {
            DaemonResponse::Error(e) => return Err(String::from_utf8(e).unwrap()),
            DaemonResponse::Success(s) => s,
        };

        let track: Option<Track> = wincode::deserialize(&d_res).map_err(|e| e.to_string())?;

        let track = match track {
            Some(t) => t,
            None => return Ok(None),
        };

        let art_fut = async {
            if let Some(a) = track.artwork.as_ref() {
                let w = if a.width == 0 { 600 } else { a.width };
                let h = if a.height == 0 { 600 } else { a.height };
                fetch_artwork(&a.url, w, h).await.ok()
            } else {
                None
            }
        };

        let lyric_fut = async { request_lyric(&track).await.ok().flatten() };

        let (artwork_b, lyrics) = tokio::join!(art_fut, lyric_fut);

        let artwork_img: Option<image::DynamicImage> = match artwork_b {
            Some(img) => tokio::task::spawn_blocking(move || image::load_from_memory(&img).ok())
                .await
                .ok()
                .flatten(),
            None => None,
        };
        Ok(Some(Self {
            track,
            artwork_img,
            lyrics,
        }))
    }

    fn draw(&self) -> Result<(), Box<dyn std::error::Error>> {
        unsafe { libc::tcflush(std::io::stdin().as_raw_fd(), libc::TCIFLUSH) };

        let mut stdout = stdout();

        stdout.execute(terminal::Clear(terminal::ClearType::All))?;

        if let Some(v) = self.artwork_img.as_ref() {
            let img = v;
            let conf = viuer::Config {
                width: Some(40),
                height: Some(20),
                x: 2,
                y: 2,
                transparent: true,
                ..Default::default()
            };

            viuer::print(img, &conf)?;
        }

        let text_x = 45;

        let mut draw_text_line =
            |y: u16, label: &str, value: Option<&str>| -> Result<(), Box<dyn std::error::Error>> {
                stdout.execute(cursor::MoveTo(text_x, y))?;
                print!("{:<50}", "");
                stdout.execute(cursor::MoveTo(text_x, y))?;
                print!("{}:  {}", label, value.unwrap_or("---"));
                Ok(())
            };

        draw_text_line(4, "TITLE", self.track.title.as_deref())?;
        draw_text_line(6, "ARTIST", self.track.artist.as_deref())?;
        draw_text_line(8, "ALBUM", self.track.album.as_deref())?;

        self.render_light_tick()?;
        stdout.flush()?;

        Ok(())
    }

    fn render_light_tick(&self) -> Result<(), Box<dyn std::error::Error>> {
        let (Some(_), Some(_)) = (self.track.duration_ms, self.track.current_ms) else {
            return Ok(());
        };

        let duration_ms: u32 = self.track.duration_ms.unwrap();
        let current_ms: u32 = self.track.current_ms.unwrap();

        let mut stdout = stdout();

        let dur = if duration_ms == 0 { 1 } else { duration_ms };
        let progress = (current_ms as f64 / dur as f64).clamp(0.0, 1.0);

        let bar_width = 30;
        let filled_count = (progress * bar_width as f64).round() as usize;
        let empty_count = bar_width - filled_count;

        let filled = "█".repeat(filled_count);
        let empty = "-".repeat(empty_count);

        let cur_sec = current_ms / 1000;
        let dur_sec = duration_ms / 1000;

        let cur_fmt = format!("{:02}:{:02}", cur_sec / 60, cur_sec % 60);
        let dur_fmt = format!("{:02}:{:02}", dur_sec / 60, dur_sec % 60);

        let text_x = 45;
        let text_y = 11;

        stdout.execute(cursor::MoveTo(text_x, text_y))?;

        print!("[{}{}]  {} / {}", filled, empty, cur_fmt, dur_fmt);

        stdout.flush()?;
        Ok(())
    }

    fn render_lyrics(&self) -> Result<(), Box<dyn std::error::Error>> {
        let lyrics = match self.lyrics.as_ref() {
            Some(l) => get_current_lyrics(l, self.track.current_ms),
            None => return Ok(()),
        };

        let mut stdout = stdout();
        let text_x = 45;
        let start_y = 14; // Positioned below the progress bar

        let [prev, current, next] = lyrics;

        //Render Previous Line (Dimmed)
        stdout.execute(cursor::MoveTo(text_x, start_y))?;
        print!("\x1b[K\x1b[2m{}\x1b[0m", prev);

        //Render Current Line (Bold/Bright with a pointer)
        stdout.execute(cursor::MoveTo(text_x, start_y + 2))?;
        print!("\x1b[K\x1b[1m> {}\x1b[0m", current);

        //Render Next Line (Dimmed)
        stdout.execute(cursor::MoveTo(text_x, start_y + 4))?;
        print!("\x1b[K\x1b[2m{}\x1b[0m", next);

        stdout.flush()?;
        Ok(())
    }
}

pub async fn run_player_loop(lyrics_enabled: bool) -> Result<(), String> {
    let mut stream = match UnixStream::connect(DAEMON_SOCKET_PATH.as_path()).await {
        Ok(s) => s,
        Err(e) => {
            return Err(format!("Daemon connection failed: {}. Is it running?", e));
        }
    };
    //Start Persistent Connection
    let request = wincode::serialize(&PlayerCommand::DisplaModeDaemon)
        .map_err(|e| format!("Failed serializing internal Command: {}", e))?;
    let len_prefix = (request.len() as u32).to_le_bytes();

    let mut len_buf = [0u8; 4];
    let mut buf;
    if let Err(e) = stream.write_all(&len_prefix).await {
        return Err(format!("Could not write to stream length prefix: {}", e));
    }
    if let Err(e) = stream.write_all(&request).await {
        return Err(format!("Could not write to stream payload: {}", e));
    }
    //Read empty vec returned by data to sync

    if let Err(e) = stream.read_exact(&mut len_buf).await {
        return Err(format!("Error reading len buf: {}", e));
    }
    let len = u32::from_le_bytes(len_buf) as usize;

    buf = vec![0u8; len];
    if let Err(e) = stream.read_exact(&mut buf).await {
        return Err(format!("Error reading payload buf: {}", e));
    }
    match DaemonResponse::get_res(buf)? {
        DaemonResponse::Error(e) => return Err(String::from_utf8(e).unwrap()),
        DaemonResponse::Success(_) => {}
    };

    let mut ticker = interval(Duration::from_millis(100));
    let mut rendered_id: Option<String> = None;
    let mut display;
    display = Display::load_current(&mut stream).await?;

    let (sender, mut receiver) = mpsc::channel::<Option<Display>>(1);

    let mut cached_display: Option<Display> = None;
    let mut active_token: Option<CancellationToken> = None;
    loop {
        tokio::select! {
            _ = ticker.tick() => {
                if let Some(d) = display.as_mut() {
                    {
                        if d.update_track(&mut stream).await.is_err() {
                            continue;
                        }
                    }
                    let current_id = d.track.id.clone();

                    if rendered_id != current_id {
                        //CLEAR SCREEN
                        let mut stdout = stdout();
                        let _ = stdout.execute(terminal::Clear(terminal::ClearType::All));

                        // FULL REDRAW
                        let is_cache_hit:bool = match &cached_display {
                            Some(cd) => {
                                cd.track.id == current_id
                            },
                            None => false
                        };
                        if is_cache_hit {
                            display = cached_display.take();
                        } else {
                            display = Display::load_current(&mut stream).await?;
                        }

                        // Draw the new track and update rendered_id
                        if let Some(new_d) = display.as_mut() {
                            if new_d.draw().is_err() {
                                continue;
                            }
                            if lyrics_enabled && new_d.render_lyrics().is_err(){
                                    continue;
                            }
                            rendered_id = new_d.track.id.clone();
                        }

                        // Spawn background prefetch for the next track
                        let sender_clone = sender.clone();
                        if let Some(old_token) = active_token {
                            old_token.cancel();
                        }
                        let token = CancellationToken::new();
                        active_token = Some(token.clone());
                        tokio::spawn(async move {
                            tokio::select! {
                                _ = token.cancelled() => {
                                }
                                res = async {
                                    Display::load_next().await
                                } => {
                                    let next_display = match res {
                                        Ok(d) => d,
                                        Err(_) => return,
                                    };
                                    if token.is_cancelled() {return};

                                    if let Err(e) = sender_clone.send(next_display).await {
                                        eprintln!("Receiver dropped, couldn't send data: {}", e);
                                    }
                                }
                            }
                        });
                    } else {
                        //SCREEN UPDATE
                        if d.render_light_tick().is_err() {
                            continue;
                        }

                        if lyrics_enabled && d.render_lyrics().is_err(){
                                continue;
                        }
                    }
                }
            }

            Some(d) = receiver.recv() => {
                cached_display = d;
            }
        }
    }
}

async fn fetch_artwork(template_url: &str, width: u32, height: u32) -> Result<Vec<u8>, String> {
    let url = template_url
        .replace("{w}", &width.to_string())
        .replace("{h}", &height.to_string());

    let bytes = reqwest::get(&url)
        .await
        .map_err(|e| e.to_string())?
        .bytes()
        .await
        .map_err(|e| e.to_string())?;

    Ok(bytes.to_vec())
}

