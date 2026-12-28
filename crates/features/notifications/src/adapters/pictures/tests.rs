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

#[test]
fn test_stuck_loads_are_given_up_and_no_more_than_four_hold_a_thread() {
    let gate = Arc::new(Gate {
        open: Mutex::new(false),
        opened: Condvar::new(),
    });
    let (entered, entries) = mpsc::channel();
    let stuck = Arc::clone(&gate);
    let read: Read = Arc::new(move |source| {
        if let Source::File(_) = source {
            entered.send(()).unwrap();
            stuck.wait();
        }
        Some(Picture::new(BinaryData::new(vec![0; 4]), Size::new(1, 1)))
    });
    let loader = PictureLoader::reading(PictureShelf::default(), read);
    let file = || image_of(vec![Source::File("/stuck".into())]);
    block_on(async {
        for _ in 0..6 {
            assert_eq!(loader.load(file()).await, Pictures::default());
        }
        let in_memory = loader.load(image_of(vec![pixels()])).await;
        assert!(in_memory.image().is_some(), "pixels still load");
    });
    assert_eq!(entries.try_iter().count(), workers::WORKERS);
    *gate.open.lock().unwrap() = true;
    gate.opened.notify_all();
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
