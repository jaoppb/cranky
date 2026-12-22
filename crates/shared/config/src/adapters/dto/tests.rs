use super::margin::{MarginConfigDto, PartialMarginConfigDto};
use super::style::PopupConfigDto;
use super::*;

#[test]
fn test_margin_dto_all() {
    let dto = MarginConfigDto::All(10);
    let domain = dto.into_domain();
    assert_eq!(domain.top().value(), 10);
    assert_eq!(domain.bottom().value(), 10);
    assert_eq!(domain.left().value(), 10);
    assert_eq!(domain.right().value(), 10);
}

#[test]
fn test_margin_dto_fields_horizontal_vertical() {
    let dto = MarginConfigDto::Fields {
        top: None,
        bottom: None,
        left: None,
        right: None,
        horizontal: Some(15),
        vertical: Some(25),
    };
    let domain = dto.into_domain();
    assert_eq!(domain.top().value(), 25);
    assert_eq!(domain.bottom().value(), 25);
    assert_eq!(domain.left().value(), 15);
    assert_eq!(domain.right().value(), 15);
}

#[test]
fn test_margin_dto_fields_override() {
    let dto = MarginConfigDto::Fields {
        top: Some(5),
        bottom: None,
        left: Some(8),
        right: None,
        horizontal: Some(15),
        vertical: Some(25),
    };
    let domain = dto.into_domain();
    assert_eq!(domain.top().value(), 5);
    assert_eq!(domain.bottom().value(), 25);
    assert_eq!(domain.left().value(), 8);
    assert_eq!(domain.right().value(), 15);
}

#[test]
fn test_partial_margin_dto_all() {
    let dto = PartialMarginConfigDto::All(10);
    let domain = dto.into_domain();
    assert_eq!(domain.top().unwrap().value(), 10);
    assert_eq!(domain.bottom().unwrap().value(), 10);
    assert_eq!(domain.left().unwrap().value(), 10);
    assert_eq!(domain.right().unwrap().value(), 10);
}

#[test]
fn test_partial_margin_dto_fields() {
    let dto = PartialMarginConfigDto::Fields {
        top: Some(5),
        bottom: None,
        left: None,
        right: None,
        horizontal: Some(15),
        vertical: None,
    };
    let domain = dto.into_domain();
    assert_eq!(domain.top().unwrap().value(), 5);
    assert!(domain.bottom().is_none());
    assert_eq!(domain.left().unwrap().value(), 15);
    assert_eq!(domain.right().unwrap().value(), 15);
}

#[test]
fn test_json_value_to_dynamic_nested() {
    use cranky_primitives::DynamicValue;
    use serde_json::json;

    let json_value = json!({
        "null": null, "bool": true, "num": 42.5, "str": "hello", "arr": [1, 2, "three"],
        "nested": { "inner": "val" }
    });

    let DynamicValue::Map(map) = root::json_value_to_dynamic(json_value) else {
        panic!("expected map");
    };
    assert_eq!(map.get("null"), Some(&DynamicValue::Null));
    assert_eq!(map.get("bool"), Some(&DynamicValue::Bool(true)));
    assert_eq!(map.get("num"), Some(&DynamicValue::Number(42.5)));
    assert_eq!(
        map.get("str"),
        Some(&DynamicValue::String("hello".to_string()))
    );
    let Some(DynamicValue::Array(arr)) = map.get("arr") else {
        panic!("expected array");
    };
    assert_eq!(arr.len(), 3);
}

#[test]
fn test_popup_config_dto_offset_default() {
    let toml_str = r#"
        behavior = "global"
    "#;
    let dto: PopupConfigDto = toml::from_str(toml_str).unwrap();
    let domain = dto.into_domain().unwrap();
    assert_eq!(domain.offset().dx(), 0);
    assert_eq!(domain.offset().dy(), 8);
}

#[test]
fn test_popup_config_dto_offset_map() {
    let toml_str = r#"
        behavior = "per_monitor"
        offset = { x = 4, y = 16 }
    "#;
    let dto: PopupConfigDto = toml::from_str(toml_str).unwrap();
    let domain = dto.into_domain().unwrap();
    assert_eq!(domain.behavior(), crate::domain::PopupBehavior::PerMonitor);
    assert_eq!(domain.offset().dx(), 4);
    assert_eq!(domain.offset().dy(), 16);
}

#[test]
fn test_popup_config_dto_offset_list() {
    let toml_str = r#"
        behavior = "global"
        offset = [2, 10]
    "#;
    let dto: PopupConfigDto = toml::from_str(toml_str).unwrap();
    let domain = dto.into_domain().unwrap();
    assert_eq!(domain.offset().dx(), 2);
    assert_eq!(domain.offset().dy(), 10);
}

#[test]
fn popup_embed_dto_subsurface() {
    let dto: PopupConfigDto = toml::from_str(r#"embed = "subsurface""#).unwrap();
    assert_eq!(
        dto.into_domain().unwrap().paint(),
        crate::domain::Paint::Subsurface
    );
}

#[test]
fn popup_embed_dto_defaults_to_composite() {
    let dto: PopupConfigDto = toml::from_str(r#"behavior = "global""#).unwrap();
    assert_eq!(
        dto.into_domain().unwrap().paint(),
        crate::domain::Paint::Composite
    );
}

#[test]
fn popup_embed_dto_rejects_unknown_value() {
    assert!(toml::from_str::<PopupConfigDto>(r#"embed = "bogus""#).is_err());
    assert!(toml::from_str::<PopupConfigDto>(r#"paint = "bogus""#).is_err());
}

#[test]
fn test_popup_paint_is_read_and_embed_is_its_deprecated_name() {
    let paint: PopupConfigDto = toml::from_str(r#"paint = "subsurface""#).unwrap();
    let embed: PopupConfigDto = toml::from_str(r#"embed = "subsurface""#).unwrap();

    assert_eq!(
        paint.into_domain().unwrap().paint(),
        crate::domain::Paint::Subsurface
    );
    assert_eq!(
        embed.into_domain().unwrap().paint(),
        crate::domain::Paint::Subsurface
    );
}

#[test]
fn test_popup_with_both_paint_and_embed_is_a_conflict() {
    let both: PopupConfigDto =
        toml::from_str("paint = \"composite\"\nembed = \"composite\"\n").unwrap();

    assert!(both.into_domain().is_err());
}

#[test]
fn modules_dto_maps_enable_to_enablement() {
    let toml_str = r#"
        [clock]
        enable = false

        [calendar]
        format = "%d"

        [time]
        enable = true
        engine = "rhai"
    "#;
    let dto: super::module::ModulesConfigDto = toml::from_str(toml_str).unwrap();
    let domain = dto.into_domain();
    let enabled = |name: &str| {
        domain
            .get(&cranky_primitives::ModuleName::new(name))
            .unwrap()
            .is_enabled()
    };
    assert!(!enabled("clock"));
    assert!(enabled("calendar"));
    assert!(enabled("time"));
}
