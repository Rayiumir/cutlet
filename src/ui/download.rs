//! Download tab: channel or video link, list, and download into the Downloads folder.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rune::tok::{self, radius, type_};
use rune::{Direction, El, ScrollSpec, TextEdit, col, row, text};

use crate::icons;
use crate::jobs;
use crate::logic::{
    VodEntry, age, channel_slug, fmt_time, parse_time, sanitize_name, unique_path, validate_url,
};

use super::widgets::{button, card, ltr_field, primary, progress_bar};
use super::{State, Status, Tab, with_ytdlp};

#[derive(Default)]
pub struct Download {
    pub url: TextEdit,
    /// Optional range; both empty means the whole video.
    pub from: TextEdit,
    pub to: TextEdit,
    videos: Vec<VodEntry>,
    load_id: u64,
    active: Option<Active>,
}

struct Active {
    title: String,
    ratio: f32,
    speed: String,
    cancel: Arc<AtomicBool>,
}

/// `None` = the whole video
fn parse_range(from: &str, to: &str) -> Result<Option<(f64, Option<f64>)>, &'static str> {
    let read = |text: &str| match text.trim() {
        "" => Ok(None),
        text => parse_time(text)
            .map(Some)
            .ok_or(tr!("download.invalid_from_or_to_time")),
    };
    match (read(from)?, read(to)?) {
        (None, None) => Ok(None),
        (from, to) => {
            let from = from.unwrap_or(0.0);
            if to.is_some_and(|to| to <= from) {
                Err(tr!("download.to_must_be_after_from"))
            } else {
                Ok(Some((from, to)))
            }
        }
    }
}

/// File name: title + a short trace of the link, so videos with the same name don't collide and
/// resuming the download of the same link is possible. Query tokens are not counted.
fn file_stem(title: &str, url: &str) -> String {
    let url = url
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .trim_end_matches('/');
    // FNV-1a: simple and stable across versions
    let id = url.bytes().fold(0x811c_9dc5_u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    });
    // The ID is the end of the name; the title is truncated so the ID doesn't get cut off.
    let title: String = sanitize_name(title).chars().take(70).collect();
    format!("{} [{id:08x}]", title.trim())
}

impl State {
    /// The "Fetch" button: the channel list or the details of a single video.
    pub fn fetch_link(&mut self) {
        let url = match validate_url(&self.download.url.text) {
            Ok(url) => url,
            Err(e) => return self.fail(e),
        };
        let (Some(proxy), Some(handle)) = (self.checked_proxy(), self.handle.clone()) else {
            return;
        };
        self.download.load_id += 1;
        self.download.videos.clear();
        let id = self.download.load_id;
        self.status = Status::Busy(tr!("download.fetching_information").into());
        std::thread::spawn(move || {
            let result = match channel_slug(&url) {
                Some(slug) => with_ytdlp(&handle, proxy.as_deref(), |bin| {
                    jobs::list_videos(&slug, proxy.as_deref(), bin)
                }),
                None => {
                    let video = if jobs::needs_ytdlp(&url) {
                        with_ytdlp(&handle, proxy.as_deref(), |bin| {
                            jobs::load(&url, proxy.as_deref(), bin)
                        })
                    } else {
                        jobs::load(&url, proxy.as_deref(), "".as_ref())
                    };
                    video.map(|video| {
                        let title = match video.title.as_str() {
                            "HLS" => "video".to_owned(),
                            _ => video.title,
                        };
                        vec![VodEntry {
                            url,
                            title,
                            duration: video.duration,
                            timestamp: None,
                            sub_only: false,
                            live: false,
                        }]
                    })
                }
            };
            handle.update(move |s, _| {
                if s.download.load_id != id {
                    return;
                }
                match &result {
                    Ok(videos) => {
                        s.status =
                            Status::Done(trf!("download.videos_found", count = videos.len()));
                        s.download.videos = videos.clone();
                    }
                    Err(e) => s.fail(e.clone()),
                }
            });
        });
    }

    fn start_download(&mut self, index: usize) {
        if self.download.active.is_some() {
            return self.fail(tr!("download.a_download_is_already_running"));
        }
        let Some(video) = self.download.videos.get(index).cloned() else {
            return;
        };
        let range = match parse_range(&self.download.from.text, &self.download.to.text) {
            Ok(range) => range,
            Err(e) => return self.fail(e),
        };
        let (Some(proxy), Some(handle)) = (self.checked_proxy(), self.handle.clone()) else {
            return;
        };
        let dir = self.settings.download_dir.clone();
        let stem = file_stem(&video.title, &video.url);
        let cancel = Arc::new(AtomicBool::new(false));
        self.download.active = Some(Active {
            title: video.title.clone(),
            ratio: 0.0,
            speed: String::new(),
            cancel: cancel.clone(),
        });
        self.status = Status::Idle;
        std::thread::spawn(move || {
            let progress = handle.clone();
            let mut shown = (-1.0f32, std::time::Instant::now());
            let mut report = move |ratio: f32, speed: String| {
                // Update the UI at most a few times per second
                if ratio != shown.0 && shown.1.elapsed().as_millis() >= 200 || ratio >= 1.0 {
                    shown = (ratio, std::time::Instant::now());
                    progress.update(move |s, _| {
                        if let Some(active) = &mut s.download.active {
                            active.ratio = ratio;
                            active.speed = speed.clone();
                        }
                    });
                }
            };
            let result: Result<PathBuf, String> = match range {
                None => {
                    let target = dir.join(format!("{stem}.mp4"));
                    if target.is_file() {
                        Err(trf!("download.already_downloaded", path = target.display()))
                    } else {
                        with_ytdlp(&handle, proxy.as_deref(), |bin| {
                            jobs::download(
                                &video.url,
                                &target,
                                proxy.as_deref(),
                                bin,
                                &cancel,
                                &mut report,
                            )
                        })
                        .map(|()| target)
                    }
                }
                // Only one range: ffmpeg cuts directly from the stream.
                Some((from, to)) => {
                    let source = if jobs::needs_ytdlp(&video.url) {
                        with_ytdlp(&handle, proxy.as_deref(), |bin| {
                            jobs::load(&video.url, proxy.as_deref(), bin)
                        })
                    } else {
                        jobs::load(&video.url, proxy.as_deref(), "".as_ref())
                    };
                    source.and_then(|source| {
                        let end = to.unwrap_or(source.duration);
                        if end <= from {
                            return Err(tr!("download.from_is_beyond_the_end").into());
                        }
                        let name = format!("{stem} {}", fmt_time(from));
                        let name = unique_path(&dir, &name)
                            .file_stem()
                            .map_or(name, |s| s.to_string_lossy().into_owned());
                        let request = jobs::ClipRequest {
                            stream: source.best,
                            start: from,
                            end,
                            exact: false,
                            dir,
                            name,
                            proxy,
                            watermark: None,
                        };
                        jobs::export(&request, &cancel, |p| report(p, String::new()))
                    })
                }
            };
            handle.update(move |s, _| {
                s.download.active = None;
                match &result {
                    Ok(path) => {
                        s.status = Status::Done(trf!("download.downloaded", path = path.display()));
                        s.refresh_library();
                    }
                    Err(e) => s.fail(e.clone()),
                }
            });
        });
    }

    fn cancel_download(&mut self) {
        if let Some(active) = &self.download.active {
            active.cancel.store(true, Ordering::Relaxed);
        }
    }
}

fn video_row(index: usize, video: &VodEntry, now: i64) -> El<State> {
    let t = tok::theme(true);
    let mut details = vec![fmt_time(video.duration)];
    details.extend(video.timestamp.map(|at| age(at, now)));
    if video.live {
        details.push(tr!("download.live").into());
    }
    if video.sub_only {
        details.push(tr!("download.subscribers_only").into());
    }
    row()
        .key(format!("vod-{index}"))
        .w_full()
        .gap(12.0)
        .padding(12.0)
        .center_y()
        .radius(radius::SM)
        .fill(t.card)
        .child(
            col()
                .grow(1.0)
                .shrink()
                .gap(4.0)
                .child(
                    row().w_full().child(
                        text(video.title.clone())
                            .font(type_::BODY)
                            .color(t.text)
                            .shrink()
                            .truncate()
                            .dir(Direction::Auto),
                    ),
                )
                .child(
                    text(details.join("  •  "))
                        .font(type_::LABEL)
                        .color(t.text_secondary)
                        .w_full(),
                ),
        )
        .child(
            button(
                &format!("get-{index}"),
                tr!("download.download"),
                &icons::DOWNLOAD,
            )
            .on_press(move |s: &mut State| s.start_download(index)),
        )
}

fn active_card(active: &Active) -> El<State> {
    let t = tok::theme(true);
    let info = format!("{:.0}%  {}", active.ratio * 100.0, active.speed);
    card("active")
        .w_full()
        .gap(8.0)
        .child(
            row().w_full().child(
                text(active.title.clone())
                    .font(type_::BODY)
                    .color(t.text)
                    .shrink()
                    .truncate()
                    .dir(Direction::Auto),
            ),
        )
        .child(
            row()
                .gap(12.0)
                .center_y()
                .child(progress_bar(active.ratio, 600.0))
                .child(
                    text(info)
                        .font(type_::LABEL)
                        .color(t.text_secondary)
                        .dir(Direction::Ltr),
                )
                .child(
                    button("stop", tr!("download.cancel"), &icons::CANCEL)
                        .on_press(State::cancel_download),
                ),
        )
}

pub fn view(s: &State) -> El<State> {
    let t = tok::theme(true);
    let d = &s.download;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);

    let link = row()
        .w_full()
        .gap(8.0)
        .child(
            ltr_field(&d.url, "url", "https://kick.com/<channel>", |s| {
                &mut s.download.url
            })
            .grow(1.0)
            .shrink()
            .on_submit(|s: &mut State, _| s.fetch_link()),
        )
        .child(
            primary("fetch", tr!("download.fetch"), &icons::SEARCH)
                .h(38.0)
                .on_press(State::fetch_link),
        );
    let caption = |label: &str| {
        text(label.to_owned())
            .font(type_::LABEL)
            .color(t.text_secondary)
    };
    let range = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(caption(tr!("download.only_this_range_from")))
        .child(ltr_field(&d.from, "from", "00:00:00", |s| &mut s.download.from).w(110.0))
        .child(caption(tr!("download.to")))
        .child(ltr_field(&d.to, "to", "00:00:00", |s| &mut s.download.to).w(110.0))
        .child(caption(tr!("download.empty_whole_video")));

    let mut list = col().key("videos").w_full().gap(6.0);
    for (index, video) in d.videos.iter().enumerate() {
        list = list.child(video_row(index, video, now));
    }

    col()
        .key("download-tab")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(10.0)
        .child(link)
        .child(range)
        .children(d.active.as_ref().map(active_card))
        .child(
            col()
                .key("video-list")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(list),
        )
        .child(
            row().w_full().justify_end().child(
                button(
                    "open-downloads",
                    tr!("download.open_download_folder"),
                    &icons::FOLDER,
                )
                .on_press(|s: &mut State| s.open_folder(s.settings.download_dir.clone())),
            ),
        )
}

pub fn demo(s: &mut State) {
    s.tab = Tab::Download;
    s.download.url = TextEdit::new("https://kick.com/raycode");
    let entry = |title: &str, duration| VodEntry {
        url: "https://kick.com/raycode/videos/x".into(),
        title: title.into(),
        duration,
        timestamp: None,
        sub_only: false,
        live: false,
    };
    s.download.videos = vec![
        entry("Sample: Counter Strike stream", 7919.0),
        entry("Sample: Uncle Roblox", 5400.0),
    ];
    s.download.active = Some(Active {
        title: "Sample: Counter Strike stream".into(),
        ratio: 0.42,
        speed: "2.10MiB/s".into(),
        cancel: Arc::default(),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_and_file_names() {
        assert_eq!(parse_range("", " "), Ok(None));
        assert_eq!(parse_range("1:00", ""), Ok(Some((60.0, None))));
        assert_eq!(parse_range("", "10"), Ok(Some((0.0, Some(10.0)))));
        assert!(parse_range("20", "10").is_err());
        assert!(parse_range("x", "").is_err());
        let name = |url| file_stem("A/B", url);
        assert!(name("https://x/1/master.m3u8").starts_with("A B ["));
        assert_ne!(
            name("https://x/1/master.m3u8"),
            name("https://x/2/master.m3u8")
        );
        assert_eq!(name("https://x/v?token=1"), name("https://x/v?token=2"));
        assert!(file_stem(&"ک".repeat(300), "u").ends_with(']'));
    }
}
