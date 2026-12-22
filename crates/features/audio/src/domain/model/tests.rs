use cranky_events::state::audio::{AudioChange, AudioDevice, AudioRequest, AudioTarget, Mute};

use super::{Acceptance, Model, Setting, Write};

fn device(name: &str, volume: u32) -> AudioDevice {
    AudioDevice::new((name.into(), name.into()), volume, Mute::Unmuted)
}

fn model(volume: u32) -> Model {
    let mut model = Model::default();
    model.read(Some(&device("sink", volume)), None);
    model
}

fn sink(change: AudioChange) -> AudioRequest {
    AudioRequest::new(AudioTarget::Sink, change)
}

fn next(model: &mut Model) -> Option<Setting> {
    model.next_write().map(|sent| sent.write().setting())
}

fn after(volume: u32, change: AudioChange) -> Option<Setting> {
    let mut model = model(volume);
    model.accept(sink(change));
    next(&mut model)
}

#[test]
fn test_a_set_volume_is_held_between_0_and_100() {
    for (asked, sent) in [(140, 100), (-3, 0), (40, 40)] {
        let got = after(50, AudioChange::SetVolume(asked));
        assert_eq!(got, Some(Setting::Volume(sent)), "{asked}");
    }
}

#[test]
fn test_a_step_stays_between_0_and_the_higher_of_100_and_the_volume() {
    for (from, delta, expected) in [(98, 5, 100), (130, -5, 125), (2, -5, 0)] {
        let got = after(from, AudioChange::StepVolume(delta));
        assert_eq!(got, Some(Setting::Volume(expected)), "{from} by {delta}");
    }
    assert_eq!(after(130, AudioChange::StepVolume(5)), None);
}

#[test]
fn test_a_change_that_changes_nothing_is_not_sent() {
    assert_eq!(after(50, AudioChange::SetVolume(50)), None);
    assert_eq!(after(50, AudioChange::SetMute(Mute::Unmuted)), None);
}

#[test]
fn test_a_request_without_a_device_is_dropped() {
    let mut model = model(50);
    let request = AudioRequest::new(AudioTarget::Source, AudioChange::ToggleMute);
    assert_eq!(model.accept(request), Acceptance::NoDevice);
    assert_eq!(next(&mut model), None);
}

#[test]
fn test_a_read_leaves_an_unsent_field_and_updates_a_settled_one() {
    let mut model = model(50);
    model.accept(sink(AudioChange::SetVolume(70)));
    let read = AudioDevice::new(("sink".into(), "sink".into()), 55, Mute::Muted);
    model.read(Some(&read), None);
    assert_eq!(next(&mut model), Some(Setting::Volume(70)));
    model.accept(sink(AudioChange::ToggleMute));
    assert_eq!(next(&mut model), Some(Setting::Mute(Mute::Unmuted)));
}

#[test]
fn test_another_device_drops_the_unsent_change_and_starts_from_its_values() {
    let mut model = model(90);
    model.accept(sink(AudioChange::SetVolume(95)));
    model.read(Some(&device("headphones", 20)), None);
    assert_eq!(next(&mut model), None);
    model.accept(sink(AudioChange::StepVolume(5)));
    assert_eq!(next(&mut model), Some(Setting::Volume(25)));
}

#[test]
fn test_a_refused_write_restores_the_value_and_drops_the_unsent_changes() {
    let mut model = model(50);
    model.accept(sink(AudioChange::SetVolume(60)));
    let sent = model.next_write().unwrap();
    model.accept(sink(AudioChange::ToggleMute));
    model.refused(sent);
    assert_eq!(next(&mut model), None);
    model.accept(sink(AudioChange::StepVolume(5)));
    assert_eq!(next(&mut model), Some(Setting::Volume(55)));
}

#[test]
fn test_unsent_changes_take_turns_in_the_order_they_were_asked() {
    let mut model = model(50);
    model.accept(sink(AudioChange::ToggleMute));
    model.accept(sink(AudioChange::SetVolume(60)));
    let first = model.next_write().unwrap().write();
    model.accept(sink(AudioChange::ToggleMute));
    assert_eq!(
        first,
        Write::new(AudioTarget::Sink, Setting::Mute(Mute::Muted))
    );
    assert_eq!(next(&mut model), Some(Setting::Volume(60)));
    assert_eq!(next(&mut model), Some(Setting::Mute(Mute::Unmuted)));
}
