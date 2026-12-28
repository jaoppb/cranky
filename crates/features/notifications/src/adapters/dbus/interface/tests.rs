//! The introspection of the hand-written interface.
use tokio::sync::mpsc;
use zbus::object_server::Interface;

use super::{CAPABILITIES, Method, Notifications};
use crate::adapters::pictures::PictureLoader;
use cranky_images::domain::shelf::PictureShelf;

fn introspection() -> String {
    let (events, _received) = mpsc::channel(1);
    let mut xml = String::new();
    let pictures = PictureLoader::new(PictureShelf::default());
    Notifications::new(events, pictures).introspect_to_writer(&mut xml, 0);
    xml
}

/// The values of the attribute `name` of the elements that start with `element`.
fn values<'xml>(xml: &'xml str, element: &str, name: &str) -> Vec<&'xml str> {
    let marker = format!("{name}=\"");
    xml.lines()
        .filter(|line| line.trim_start().starts_with(element))
        .filter_map(|line| line.split_once(&marker)?.1.split('"').next())
        .collect()
}

/// The types of the arguments of the member `name`, with their directions.
fn signature_of(xml: &str, name: &str) -> (String, String) {
    let body = xml.split(&format!("name=\"{name}\">")).nth(1).unwrap();
    let body = body.split("</").next().unwrap();
    let types = |direction: &str| {
        let lines = body.lines().filter(|line| line.contains(direction));
        let lines = lines.collect::<Vec<_>>().join("\n");
        values(&lines, "<arg", "type").concat()
    };
    (types("\"in\""), types("\"out\""))
}

#[test]
fn test_the_introspection_names_the_members_of_the_specification() {
    let xml = introspection();
    assert_eq!(
        values(&xml, "<interface", "name"),
        ["org.freedesktop.Notifications"]
    );
    assert_eq!(
        values(&xml, "<method", "name"),
        [
            "Notify",
            "CloseNotification",
            "GetCapabilities",
            "GetServerInformation"
        ]
    );
    assert_eq!(
        values(&xml, "<signal", "name"),
        ["NotificationClosed", "ActionInvoked", "ActivationToken"]
    );
}

#[test]
fn test_activation_token_carries_the_number_and_the_token() {
    let xml = introspection();
    let declared = xml
        .split("<signal name=\"ActivationToken\">")
        .nth(1)
        .unwrap();
    let declared = declared.split("</signal>").next().unwrap();
    assert_eq!(values(declared, "<arg", "name"), ["id", "activation_token"]);
    assert_eq!(values(declared, "<arg", "type"), ["u", "s"]);
}

#[test]
fn test_action_invoked_carries_the_number_and_the_key() {
    let xml = introspection();
    let declared = xml.split("<signal name=\"ActionInvoked\">").nth(1).unwrap();
    let declared = declared.split("</signal>").next().unwrap();
    assert_eq!(values(declared, "<arg", "name"), ["id", "action_key"]);
    assert_eq!(values(declared, "<arg", "type"), ["u", "s"]);
}

#[test]
fn test_actions_are_advertised() {
    assert!(CAPABILITIES.contains(&"actions"));
    assert!(CAPABILITIES.contains(&"icon-static"));
}

#[test]
fn test_each_method_has_the_signature_of_the_specification() {
    let xml = introspection();
    let signature = |name: &str| signature_of(&xml, name);
    let pair = |taken: &str, given: &str| (taken.to_owned(), given.to_owned());
    assert_eq!(signature("Notify"), pair("susssasa{sv}i", "u"));
    assert_eq!(signature("CloseNotification"), pair("u", ""));
    assert_eq!(signature("GetCapabilities"), pair("", "as"));
    assert_eq!(signature("GetServerInformation"), pair("", "ssss"));
}

#[test]
fn test_every_member_the_introspection_declares_is_dispatched() {
    let xml = introspection();
    for name in values(&xml, "<method", "name") {
        assert_eq!(Method::named(name).map(Method::name), Some(name));
    }
    assert_eq!(Method::named("ActionInvoked"), None);
}
