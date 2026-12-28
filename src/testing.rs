//! What the widget tests share: a private display, a private home, a stand-in
//! for wallr, and helpers to reach widgets.
//!
//! Every test owns its process, which `cargo nextest` guarantees and `cargo
//! test` does not: GTK belongs to one thread, and the environment to the whole
//! process.

use std::cell::Cell;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use adw::prelude::*;
use adw::{glib, gtk};
use tempfile::TempDir;

use crate::wallr;

/// Generous, since a loaded CI runner decodes images slowly.
const PATIENCE: Duration = Duration::from_secs(10);

/// A display and a home directory that only this test uses, so that no test can
/// change the wallpaper or the settings of whoever runs it.
pub(crate) struct Desktop {
    dir: TempDir,
    display: Child,
}

impl Desktop {
    /// Call first: the environment must be set before GLib reads any of it.
    pub(crate) fn start() -> Self {
        // Tests look for English texts, whatever the desktop of whoever runs
        // them.
        Self::start_in("en")
    }

    /// Like [`Self::start`], for a user of another language.
    pub(crate) fn start_in(language: &str) -> Self {
        assert!(
            std::env::var_os("NEXTEST").is_some(),
            "widget tests need one process each: run them with `mise test`"
        );
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        std::fs::create_dir(home.join("run")).unwrap();
        // SAFETY: the process runs this one test, and no thread that reads the
        // environment has been started yet.
        unsafe {
            std::env::set_var("HOME", home);
            std::env::set_var("LANGUAGE", language);
            std::env::set_var("LC_ALL", "C.UTF-8");
            std::env::set_var("XDG_CONFIG_HOME", home.join("config"));
            std::env::set_var("XDG_CACHE_HOME", home.join("cache"));
            std::env::set_var("XDG_DATA_HOME", home.join("data"));
            std::env::set_var("XDG_RUNTIME_DIR", home.join("run"));
            std::env::set_var("WALLR_SOCKET", home.join("run/wallr.sock"));
            std::env::set_var("WALLR_CONFIG", home.join("config/wallr/config.yaml"));
            std::env::set_var("GDK_BACKEND", "broadway");
            std::env::set_var("BROADWAY_DISPLAY", ":5");
            // No GPU on a CI runner.
            std::env::set_var("GSK_RENDERER", "cairo");
            // Nothing of the user's session may be read or reached.
            std::env::set_var("GSETTINGS_BACKEND", "memory");
            std::env::set_var("DBUS_SESSION_BUS_ADDRESS", "disabled:");
            std::env::set_var("ADW_DISABLE_PORTAL", "1");
            std::env::set_var("GTK_A11Y", "none");
            std::env::remove_var("WAYLAND_DISPLAY");
            std::env::remove_var("DISPLAY");
        }
        let display = Command::new("gtk4-broadwayd")
            // Instead of the TCP port it would otherwise share between tests.
            .arg("--unixsocket")
            .arg(home.join("run/http.sock"))
            .arg(":5")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("gtk4-broadwayd is needed, see CONTRIBUTING.md");
        let desktop = Self { dir, display };
        // The number in the file name is the display number plus one.
        let socket = desktop.home().join("run/broadway6.socket");
        until("the display server listens", || {
            UnixStream::connect(&socket).is_ok()
        });
        adw::init().unwrap();
        desktop
    }

    pub(crate) fn home(&self) -> &Path {
        self.dir.path()
    }

    /// Write a small image, and return its path.
    pub(crate) fn image(&self, relative: &str) -> PathBuf {
        let path = self.file(relative, "");
        image::RgbImage::new(64, 40).save(&path).unwrap();
        path
    }

    /// Write a file, and return its path.
    pub(crate) fn file(&self, relative: &str, content: &str) -> PathBuf {
        let path = self.home().join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, content).unwrap();
        path
    }

    /// Start a stand-in for the wallr daemon on this desktop's socket.
    pub(crate) fn wallr(&self) -> Wallr {
        let daemon = Wallr::default();
        let answers = daemon.clone();
        wallr::serve(
            &self.home().join("run/wallr.sock"),
            Arc::new(move |request: &str| answers.answer(request)),
        );
        daemon
    }

    /// Put `widget` on screen, which is when lists create their rows.
    pub(crate) fn show(&self, widget: &impl IsA<gtk::Widget>) -> gtk::Window {
        let window = gtk::Window::builder()
            .default_width(800)
            .default_height(600)
            .child(widget)
            .build();
        window.present();
        window
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        let _ = self.display.kill();
        let _ = self.display.wait();
    }
}

/// How the stand-in daemon behaves. Change it at any point of a test.
#[derive(Clone)]
pub(crate) struct Behaviour {
    /// Hang up without answering, like a daemon that crashed.
    pub(crate) offline: bool,
    pub(crate) version: &'static str,
    /// Refuse to change the monitors, with this message.
    pub(crate) refusal: Option<&'static str>,
}

#[derive(Clone)]
pub(crate) struct Wallr {
    behaviour: Arc<Mutex<Behaviour>>,
    requests: Arc<Mutex<Vec<String>>>,
}

impl Default for Wallr {
    fn default() -> Self {
        Self {
            behaviour: Arc::new(Mutex::new(Behaviour {
                offline: false,
                version: "0.13.0",
                refusal: None,
            })),
            requests: Arc::default(),
        }
    }
}

impl Wallr {
    pub(crate) fn behave(&self, change: impl FnOnce(&mut Behaviour)) {
        change(&mut self.behaviour.lock().unwrap());
    }

    /// The requests to display a wallpaper, oldest first.
    pub(crate) fn previews(&self) -> Vec<String> {
        let requests = self.requests.lock().unwrap();
        requests
            .iter()
            .filter(|request| request.contains("\"preview\""))
            .cloned()
            .collect()
    }

    /// How many times the daemon was told to read its configuration again.
    pub(crate) fn reloads(&self) -> usize {
        let requests = self.requests.lock().unwrap();
        requests
            .iter()
            .filter(|request| request.contains("\"reload\""))
            .count()
    }

    fn answer(&self, request: &str) -> Option<String> {
        self.requests
            .lock()
            .unwrap()
            .push(request.trim_end().to_owned());
        let behaviour = self.behaviour.lock().unwrap().clone();
        if behaviour.offline {
            return None;
        }
        let (success, message) = if request.contains("\"status\"") {
            (true, "wallr daemon running".to_owned())
        } else if request.contains("\"info\"") {
            (true, format!("wallr v{}", behaviour.version))
        } else if request.contains("\"monitor_list\"") {
            (true, "DP-1: 3840x2160".to_owned())
        } else if request.contains("\"history_list\"") {
            (true, "[DP-1] #1  1797990315  /walls/before.jpg".to_owned())
        } else if let Some(refusal) = behaviour.refusal {
            (false, refusal.to_owned())
        } else {
            (true, String::new())
        };
        let response = serde_json::json!({ "success": success, "message": message });
        Some(format!("{response}\n"))
    }
}

/// Run the main loop until `done`, and fail with `what` if it never is.
pub(crate) fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting until {what}");
        step();
    }
}

/// Run the main loop for `duration`, to show that something does not happen.
pub(crate) fn pass(duration: Duration) {
    let over = Rc::new(Cell::new(false));
    let flag = Rc::clone(&over);
    glib::timeout_add_local_once(duration, move || flag.set(true));
    while !over.get() {
        step();
    }
}

fn step() {
    if !glib::MainContext::default().iteration(false) {
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Every widget of type `T` in `root`, `root` included.
pub(crate) fn all<T: IsA<gtk::Widget>>(root: &impl IsA<gtk::Widget>) -> Vec<T> {
    fn walk<T: IsA<gtk::Widget>>(widget: &gtk::Widget, found: &mut Vec<T>) {
        if let Some(widget) = widget.downcast_ref::<T>() {
            found.push(widget.clone());
        }
        let mut child = widget.first_child();
        while let Some(widget) = child {
            walk(&widget, found);
            child = widget.next_sibling();
        }
    }
    let mut found = Vec::new();
    walk(root.upcast_ref(), &mut found);
    found
}

/// The first widget of type `T` in `root` that is `wanted`.
pub(crate) fn find<T: IsA<gtk::Widget>>(
    root: &impl IsA<gtk::Widget>,
    wanted: impl Fn(&T) -> bool,
) -> Option<T> {
    all::<T>(root).into_iter().find(|widget| wanted(widget))
}

/// The label showing exactly `text`, if there is one.
pub(crate) fn label(root: &impl IsA<gtk::Widget>, text: &str) -> Option<gtk::Label> {
    find(root, |label: &gtk::Label| label.text() == text)
}

/// The button with this label or tooltip.
pub(crate) fn button(root: &impl IsA<gtk::Widget>, text: &str) -> gtk::Button {
    find(root, |button: &gtk::Button| {
        button.label().is_some_and(|label| label == text)
            || button.tooltip_text().is_some_and(|tip| tip == text)
    })
    .unwrap_or_else(|| panic!("no button `{text}`"))
}
