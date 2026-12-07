//! Log viewer of the Logs tab: reads the log folder on a worker, shows the
//! lines in local time and filters them by level, day and text.
//!
//! Behaviour: docs/BEHAVIOUR.md § Logs. Parsing and filtering are in
//! `cloudshot::model::log`; reading is `actions::logs::Reader`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

use chrono::{Datelike, TimeZone};
use cloudshot::model::log::{Day, Entry, Filter, Level, LevelFilter};
use eframe::egui::{self, RichText, TextWrapMode};

use crate::actions::logs::Reader;
use crate::i18n::Catalog;

/// The most recent lines kept in memory; older ones are not shown.
pub(super) const MAX_ROWS: usize = 100_000;

/// How often "Follow" reads the folder again.
const FOLLOW_INTERVAL: Duration = Duration::from_secs(2);

/// One line as shown.
struct Row {
    /// Local time, `2026-12-07 11:50:09.015`.
    time: String,
    /// Local day.
    day: Day,
    level: Level,
    text: String,
    /// The whole line in lower case, for the search.
    haystack: String,
}

impl Row {
    fn new(entry: &Entry) -> Self {
        let (time, day) = local_time(entry);
        let haystack = format!("{time} {} {}", entry.level.tag(), entry.text).to_lowercase();
        Self {
            time,
            day,
            level: entry.level,
            text: entry.text.clone(),
            haystack,
        }
    }

    /// The line as copied: local time, level, text.
    fn copy_text(&self) -> String {
        format!("{} {:>5} {}", self.time, self.level.tag(), self.text)
    }
}

/// The local time and day of an entry; UTC when the conversion fails.
fn local_time(entry: &Entry) -> (String, Day) {
    let t = entry.time;
    let utc = chrono::NaiveDate::from_ymd_opt(t.day.year, t.day.month, t.day.day)
        .and_then(|d| d.and_hms_micro_opt(t.hour, t.minute, t.second.min(59), t.micros));
    let Some(utc) = utc else {
        let text = format!("{} {:02}:{:02}:{:02}", t.day, t.hour, t.minute, t.second);
        return (text, t.day);
    };
    let local = chrono::Utc
        .from_utc_datetime(&utc)
        .with_timezone(&chrono::Local);
    let day = Day {
        year: local.year(),
        month: local.month(),
        day: local.day(),
    };
    (local.format("%Y-%m-%d %H:%M:%S%.3f").to_string(), day)
}

/// What the worker sends back.
enum Update {
    /// New contents: the rows (newest [`MAX_ROWS`]), how many entries the
    /// files hold, and the days with lines, newest first.
    Rows {
        rows: Arc<Vec<Row>>,
        total: usize,
        days: Vec<Day>,
    },
    /// Nothing changed since the last read.
    Unchanged,
    /// The folder cannot be read (the details are logged).
    Failed,
}

/// The reading thread: each request reads what was appended since the
/// last one.
struct Worker {
    requests: Sender<PathBuf>,
    updates: Receiver<Update>,
}

impl Worker {
    fn start() -> Option<Self> {
        let (requests, rx) = mpsc::channel::<PathBuf>();
        let (tx, updates) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("log-viewer".into())
            .spawn(move || {
                let mut reader = Reader::default();
                let mut first = true;
                for dir in rx {
                    let update = match reader.refresh(&dir) {
                        Ok(changed) if changed || first => rows(&reader),
                        Ok(_) => Update::Unchanged,
                        Err(e) => {
                            tracing::warn!(dir = %dir.display(), error = %e, "cannot read the logs");
                            Update::Failed
                        }
                    };
                    first = false;
                    if tx.send(update).is_err() {
                        break;
                    }
                }
            });
        match spawned {
            Ok(_) => Some(Self { requests, updates }),
            Err(e) => {
                tracing::warn!(error = %e, "cannot start the log viewer thread");
                None
            }
        }
    }
}

fn rows(reader: &Reader) -> Update {
    let total = reader.len();
    let rows: Vec<Row> = reader
        .entries()
        .skip(total.saturating_sub(MAX_ROWS))
        .map(Row::new)
        .collect();
    let mut days: Vec<Day> = rows.iter().map(|r| r.day).collect();
    days.sort_unstable_by(|a, b| b.cmp(a));
    days.dedup();
    Update::Rows {
        rows: Arc::new(rows),
        total,
        days,
    }
}

/// The viewer's state.
#[derive(Default)]
pub(super) struct Viewer {
    worker: Option<Worker>,
    /// A read is running.
    loading: bool,
    failed: bool,
    last_read: Option<Instant>,
    rows: Arc<Vec<Row>>,
    total: usize,
    days: Vec<Day>,
    levels: LevelFilter,
    query: String,
    day: Option<Day>,
    follow: bool,
    /// Indices of the rows that pass the filter, and the filter used.
    shown: Vec<usize>,
    applied: Option<Filter>,
    /// Lines copied by the last "Copy", shown until the filter changes.
    copied: Option<usize>,
}

impl Viewer {
    /// Reads `dir` again (at once, or when the current read ends).
    pub(super) fn reload(&mut self, dir: &Path) {
        if self.worker.is_none() {
            self.worker = Worker::start();
        }
        let Some(worker) = &self.worker else { return };
        if self.loading {
            return;
        }
        if worker.requests.send(dir.to_path_buf()).is_ok() {
            self.loading = true;
            self.last_read = Some(Instant::now());
        }
    }

    fn poll(&mut self) {
        let Some(worker) = &self.worker else { return };
        match worker.updates.try_recv() {
            Ok(Update::Rows { rows, total, days }) => {
                self.loading = false;
                self.failed = false;
                self.rows = rows;
                self.total = total;
                if self.day.is_some_and(|d| !days.contains(&d)) {
                    self.day = None;
                }
                self.days = days;
                self.applied = None;
            }
            Ok(Update::Unchanged) => self.loading = false,
            Ok(Update::Failed) => {
                self.loading = false;
                self.failed = true;
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.loading = false;
                self.worker = None;
            }
        }
    }

    /// Recomputes the shown rows when the filter or the rows changed.
    fn apply_filter(&mut self) {
        let filter = Filter::new(self.levels, &self.query, self.day);
        if self.applied.as_ref() == Some(&filter) {
            return;
        }
        self.shown = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| filter.matches(r.level, r.day, &r.haystack))
            .map(|(i, _)| i)
            .collect();
        self.applied = Some(filter);
        self.copied = None;
    }

    /// The controls, the status line and the lines, filling `ui`.
    pub(super) fn show(&mut self, ui: &mut egui::Ui, catalog: &Catalog, dir: &Path) {
        let t = |key: &str| catalog.t(&format!("settings.logs.{key}"));
        if self.worker.is_none() && self.last_read.is_none() {
            self.reload(dir);
        }
        self.poll();
        if self.follow
            && !self.loading
            && self
                .last_read
                .is_none_or(|t| t.elapsed() >= FOLLOW_INTERVAL)
        {
            self.reload(dir);
        }
        if self.loading || self.follow {
            ui.ctx().request_repaint_after(Duration::from_millis(200));
        }

        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .hint_text(t("search"))
                    .desired_width(180.0),
            );
            let all_days = t("all_days");
            egui::ComboBox::from_id_salt("log_day")
                .selected_text(self.day.map_or(all_days.clone(), |d| d.to_string()))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.day, None, all_days);
                    for d in &self.days {
                        ui.selectable_value(&mut self.day, Some(*d), d.to_string());
                    }
                });
            ui.checkbox(&mut self.follow, t("follow"));
        });
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.levels.error, t("show_error"));
            ui.checkbox(&mut self.levels.warn, t("show_warn"));
            ui.checkbox(&mut self.levels.info, t("show_info"));
            ui.checkbox(&mut self.levels.debug, t("show_debug"));
        });
        self.apply_filter();
        ui.horizontal(|ui| {
            if ui.button(t("reload")).clicked() {
                self.reload(dir);
            }
            if ui
                .add_enabled(!self.shown.is_empty(), egui::Button::new(t("copy")))
                .clicked()
            {
                let text: Vec<String> = self
                    .shown
                    .iter()
                    .filter_map(|&i| self.rows.get(i))
                    .map(Row::copy_text)
                    .collect();
                ui.ctx().copy_text(text.join("\n"));
                self.copied = Some(text.len());
            }
            if self.loading {
                ui.spinner();
            }
            ui.weak(self.status(catalog));
        });
        ui.add_space(4.0);
        self.lines(ui);
    }

    fn status(&self, catalog: &Catalog) -> String {
        if self.failed {
            return catalog.t("settings.logs.read_failed");
        }
        if let Some(n) = self.copied {
            return catalog.t_args("settings.logs.copied", &[("count", &n.to_string())]);
        }
        let shown = self.shown.len().to_string();
        let total = self.rows.len().to_string();
        if self.total > self.rows.len() {
            catalog.t_args(
                "settings.logs.count_limited",
                &[("shown", &shown), ("total", &total)],
            )
        } else {
            catalog.t_args(
                "settings.logs.count",
                &[("shown", &shown), ("total", &total)],
            )
        }
    }

    fn lines(&self, ui: &mut egui::Ui) {
        let height = ui.text_style_height(&egui::TextStyle::Monospace);
        let error = ui.visuals().error_fg_color;
        let warn = ui.visuals().warn_fg_color;
        let weak = ui.visuals().weak_text_color();
        let normal = ui.visuals().text_color();
        egui::Frame::group(ui.style()).show(ui, |ui| {
            egui::ScrollArea::both()
                .auto_shrink(false)
                .stick_to_bottom(self.follow)
                .show_rows(ui, height, self.shown.len(), |ui, range| {
                    ui.style_mut().wrap_mode = Some(TextWrapMode::Extend);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for &i in &self.shown[range] {
                        let Some(row) = self.rows.get(i) else {
                            continue;
                        };
                        let color = match row.level {
                            Level::Error => error,
                            Level::Warn => warn,
                            Level::Info => normal,
                            Level::Debug | Level::Trace => weak,
                        };
                        // One line per entry; a message with line breaks
                        // shows its first line and the rest on hover.
                        let mut lines = row.text.lines();
                        let first = lines.next().unwrap_or_default();
                        let more = lines.next().is_some();
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&row.time).monospace().color(weak));
                            ui.label(
                                RichText::new(format!("{:>5}", row.level.tag()))
                                    .monospace()
                                    .color(color),
                            );
                            let text = if more {
                                format!("{first} …")
                            } else {
                                first.to_string()
                            };
                            let label = ui.label(RichText::new(text).monospace().color(color));
                            if more {
                                label.on_hover_text(RichText::new(&row.text).monospace());
                            }
                        });
                    }
                });
        });
    }
}
