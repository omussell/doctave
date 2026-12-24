use std::path::PathBuf;
use std::sync::mpsc::channel;

use crossbeam_channel::Sender;
use notify::{recommended_watcher, Event, EventKind, RecursiveMode, Watcher as NotifyWatcher};

pub struct Watcher {
    paths: Vec<PathBuf>,
    channel: Sender<(PathBuf, String)>,
}

impl Watcher {
    pub fn new(paths: Vec<PathBuf>, channel: Sender<(PathBuf, String)>) -> Self {
        Watcher { paths, channel }
    }

    pub fn run(self) {
        let (tx, rx) = channel::<Event>();
        let mut watcher = recommended_watcher(move |res: Result<Event, notify::Error>| {
            if let Ok(event) = res {
                let _ = tx.send(event);
            }
        })
        .unwrap();

        for path in &self.paths {
            if path.exists() {
                watcher.watch(path, RecursiveMode::Recursive).unwrap();
            }
        }

        loop {
            let should_continue = match rx.recv() {
                Ok(event) => match event.paths.into_iter().next() {
                    Some(path) => match event.kind {
                        EventKind::Create(_) => self.notify(path, "created"),
                        EventKind::Modify(_) => self.notify(path, "updated"),
                        EventKind::Remove(_) => self.notify(path, "deleted"),
                        _ => true,
                    },
                    None => true,
                },
                Err(e) => {
                    println!("watch error: {:?}", e);
                    true
                }
            };

            if !should_continue {
                break;
            }
        }
    }

    /// Notifies the listening end (Main thread) that there the paths
    /// being monitored have updated.
    ///
    /// Returns false if the notification could not be send, meaning
    /// the main thread has gone away.
    fn notify<S: Into<String>>(&self, path: PathBuf, msg: S) -> bool {
        self.channel.send((path, msg.into())).is_ok()
    }
}