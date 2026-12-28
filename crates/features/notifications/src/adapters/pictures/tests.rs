//! What the loader reads, and how much it lets get stuck.
use std::sync::mpsc;
use std::sync::{Condvar, Mutex};

use cranky_images::domain::raw::Alpha;
use cranky_primitives::{BinaryData, Size};
use cranky_test_utils::{TestHome, block_on};

use super::*;

fn pixels() -> Source {
    let pixels = RawPixels::new((1, 1, 3), (Alpha::Absent, (8, 3)), &[1, 2, 3]);
    Source::Pixels(pixels)
}

fn image_of(sources: Vec<Source>) -> Sources {
    Sources {
        image: sources,
        icon: Vec::new(),
    }
}

#[test]
fn test_a_refused_source_falls_through_to_the_next() {
    let home = TestHome::new("notification-pictures");
    let loader = PictureLoader::new(PictureShelf::default());
    let missing = Source::File(home.path().join("none.png"));
    let device = Source::File("/dev/null".into());
    let found = block_on(loader.load(image_of(vec![missing, device, pixels()])));
    let held = found.image().unwrap().picture();
    assert_eq!(held.size(), Size::new(1, 1));
    assert_eq!(found.icon(), None);
}

/// Waits for ever on a file, as a mount that went away does, and counts who waits.
struct Gate {
    open: Mutex<bool>,
    opened: Condvar,
}

impl Gate {
    fn wait(&self) {
        let open = self.open.lock().unwrap();
        drop(self.opened.wait_while(open, |open| !*open).unwrap());
    }
}

/// A loader whose files wait at `gate`, saying each time one got a thread.
fn gated(gate: &Arc<Gate>) -> (PictureLoader, mpsc::Receiver<()>) {
    let (entered, entries) = mpsc::channel();
    let stuck = Arc::clone(gate);
    let read: Read = Arc::new(move |source| {
        if let Source::File(_) = source {
            entered.send(()).unwrap();
            stuck.wait();
        }
        Some(Picture::new(BinaryData::new(vec![0; 4]), Size::new(1, 1)))
    });
    let loader = PictureLoader::reading(PictureShelf::default(), read);
    (loader, entries)
}

fn closed() -> Arc<Gate> {
    Arc::new(Gate {
        open: Mutex::new(false),
        opened: Condvar::new(),
    })
}

fn open(gate: &Gate) {
    *gate.open.lock().unwrap() = true;
    gate.opened.notify_all();
}

fn stuck_file() -> Vec<Source> {
    vec![Source::File("/stuck".into())]
}

#[test]
fn test_stuck_loads_are_given_up_and_no_more_than_four_hold_a_thread() {
    let gate = closed();
    let (loader, entries) = gated(&gate);
    block_on(async {
        for _ in 0..6 {
            let found = loader.load(image_of(stuck_file())).await;
            assert_eq!(found, Pictures::default());
        }
        let in_memory = loader.load(image_of(vec![pixels()])).await;
        assert!(in_memory.image().is_some(), "pixels still load");
    });
    assert_eq!(entries.try_iter().count(), workers::WORKERS);
    open(&gate);
}

#[test]
fn test_a_stuck_image_leaves_the_icon_its_own_time() {
    let gate = closed();
    let (loader, _entries) = gated(&gate);
    let both = Sources {
        image: stuck_file(),
        icon: vec![pixels()],
    };
    let found = block_on(loader.load(both));
    assert!(found.image().is_none() && found.icon().is_some());
    open(&gate);
}

#[test]
fn test_one_thread_reads_load_after_load() {
    let (entered, entries) = mpsc::channel();
    let read: Read = Arc::new(move |_| {
        entered.send(std::thread::current().id()).unwrap();
        Some(Picture::new(BinaryData::new(vec![0; 4]), Size::new(1, 1)))
    });
    let loader = PictureLoader::reading(PictureShelf::default(), read);
    block_on(async {
        for _ in 0..5 {
            loader.load(image_of(vec![pixels()])).await;
        }
    });
    let threads: std::collections::HashSet<_> = entries.try_iter().collect();
    assert_eq!(threads.len(), 1);
}
