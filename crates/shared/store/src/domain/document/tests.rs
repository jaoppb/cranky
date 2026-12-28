use super::*;

/// A text value that makes the file of a document holding it under `k` exactly `bytes` long.
fn filling(bytes: usize) -> Value {
    let around = r#"{"v":1,"data":{"k":""}}"#.len();
    Value::Text("a".repeat(bytes.saturating_sub(around)))
}

#[test]
fn test_the_file_has_a_version_and_the_data() {
    let mut document = Document::default();
    document.set("month", Value::Integer(3)).unwrap();

    assert_eq!(document.encode(), br#"{"v":1,"data":{"month":3}}"#);
}

#[test]
fn test_a_file_of_64_kib_is_accepted_and_one_byte_more_changes_nothing() {
    let mut document = Document::default();
    document.set("k", filling(65_536)).unwrap();
    let before = document.clone();

    let refused = document.set("k", filling(65_537));

    assert!(matches!(refused, Err(StoreError::TooLarge { .. })));
    assert_eq!(document, before);
}

#[test]
fn test_a_new_key_that_does_not_fit_is_not_left_behind() {
    let mut document = Document::default();
    document.set("k", filling(65_536)).unwrap();

    let refused = document.set("other", Value::Null);

    assert!(matches!(refused, Err(StoreError::TooLarge { .. })));
    assert_eq!(document.get("other"), None);
}

#[test]
fn test_a_key_is_1_to_128_bytes() {
    let mut document = Document::default();
    for key in [String::new(), "é".repeat(65)] {
        let refused = document.set(&key, Value::Null);
        assert!(matches!(refused, Err(StoreError::Key { .. })), "{key}");
        assert!(matches!(document.delete(&key), Err(StoreError::Key { .. })));
    }
    assert!(document.set(&"a".repeat(128), Value::Null).is_ok());
}

#[test]
fn test_a_flawed_value_is_refused_by_name() {
    let mut document = Document::default();

    let refused = document.set("ratio", Value::Float(f64::NAN));

    assert!(refused.unwrap_err().to_string().contains("\"ratio\""));
    assert!(document.is_empty());
}

#[test]
fn test_setting_the_same_value_or_deleting_a_missing_key_alters_nothing() {
    let mut document = Document::default();
    assert_eq!(
        document.set("k", Value::Integer(1)).unwrap(),
        Change::Altered
    );

    assert_eq!(
        document.set("k", Value::Integer(1)).unwrap(),
        Change::Unchanged
    );
    assert_eq!(document.delete("missing").unwrap(), Change::Unchanged);
    assert_eq!(
        document.set("k", Value::Float(1.0)).unwrap(),
        Change::Altered
    );
}

#[test]
fn test_bytes_that_are_not_saved_data_say_why() {
    let decode = |text: &str| Document::decode(text.as_bytes()).unwrap_err();

    assert!(matches!(decode("{"), FileFault::NotJson(_)));
    assert!(matches!(
        decode(r#"{"v":2,"data":{}}"#),
        FileFault::Version(_)
    ));
    let long_key = format!(r#"{{"v":1,"data":{{"{}":1}}}}"#, "a".repeat(129));
    let deep = format!(
        r#"{{"v":1,"data":{{"k":{}{}}}}}"#,
        "[".repeat(17),
        "]".repeat(17)
    );
    for shape in [
        "[]",
        r#"{"data":{}}"#,
        r#"{"v":1}"#,
        r#"{"v":1,"data":[]}"#,
        r#"{"v":1,"data":{},"more":1}"#,
        r#"{"v":1,"data":{"k":18446744073709551615}}"#,
        &long_key,
        &deep,
    ] {
        assert!(matches!(decode(shape), FileFault::Shape), "{shape}");
    }
}
