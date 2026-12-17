//! The method-call and property reads of the zbus connection adapter, and the conversion of
//! zbus variants into `DBusValue`.
use std::collections::HashMap;

use crate::domain::{
    BusObject, BusType, DBusArg, DBusValue, Destination, Interface, MethodCall, PropertiesMap,
    PropertyName, QualifiedMember,
};
use crate::ports::DbusConnectionError;

use super::adapter::{Connected, ZbusConnectionAdapter};

impl ZbusConnectionAdapter<Connected> {
    pub(crate) async fn call_method_impl(
        &self,
        object: &BusObject,
        method: &QualifiedMember,
    ) -> Result<DBusValue, DbusConnectionError> {
        let conn = self.get_conn(object.bus())?;
        let msg = conn
            .call_method(
                Some(object.destination().as_str()),
                object.path().as_str(),
                Some(method.interface().as_str()),
                method.member().as_str(),
                &(),
            )
            .await
            .map_err(|error| DbusConnectionError::MethodCallFailed(error.to_string()))?;
        parse_body(&msg.body())
            .map_err(|error| DbusConnectionError::MethodCallFailed(error.to_string()))
    }

    pub(crate) async fn call_impl(
        &self,
        object: &BusObject,
        call: &MethodCall,
    ) -> Result<DBusValue, DbusConnectionError> {
        let conn = self.get_conn(object.bus())?;
        let body = build_body(call.args())?;
        let msg = conn
            .call_method(
                Some(object.destination().as_str()),
                object.path().as_str(),
                Some(call.member().interface().as_str()),
                call.member().member().as_str(),
                &body,
            )
            .await
            .map_err(|error| DbusConnectionError::MethodCallFailed(error.to_string()))?;
        parse_body(&msg.body())
            .map_err(|error| DbusConnectionError::MethodCallFailed(error.to_string()))
    }

    pub(crate) async fn get_all_properties_impl(
        &self,
        object: &BusObject,
        interface: &Interface,
    ) -> Result<PropertiesMap, DbusConnectionError> {
        let conn = self.get_conn(object.bus())?;
        let msg = conn
            .call_method(
                Some(object.destination().as_str()),
                object.path().as_str(),
                Some("org.freedesktop.DBus.Properties"),
                "GetAll",
                &(interface.as_str(),),
            )
            .await
            .map_err(|error| DbusConnectionError::MethodCallFailed(error.to_string()))?;

        let msg_body = msg.body();
        let dict: HashMap<String, zbus::Variant<'_>> = msg_body.deserialize().map_err(|error| {
            DbusConnectionError::MethodCallFailed(format!(
                "Failed to deserialize properties: {error}"
            ))
        })?;

        let mut map = HashMap::new();
        for (key, value) in dict {
            map.insert(PropertyName::new(key), parse_value(&value));
        }

        Ok(PropertiesMap::new(map))
    }

    pub(crate) async fn list_names_impl(
        &self,
        bus: BusType,
    ) -> Result<Vec<Destination>, DbusConnectionError> {
        let conn = self.get_conn(bus)?;
        let msg = conn
            .call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "ListNames",
                &(),
            )
            .await
            .map_err(|error| DbusConnectionError::MethodCallFailed(error.to_string()))?;

        let names: Vec<String> = msg.body().deserialize().map_err(|error| {
            DbusConnectionError::MethodCallFailed(format!("Failed to deserialize names: {error}"))
        })?;

        Ok(names.into_iter().map(Destination::new).collect())
    }
}

/// The message body that carries `args` as its arguments, in order.
fn build_body(args: &[DBusArg]) -> Result<zbus::Structure<'static>, DbusConnectionError> {
    let mut builder = zbus::Structure::builder();
    for arg in args {
        builder = builder.append_field(to_variant(arg)?);
    }
    builder
        .build()
        .map_err(|error| DbusConnectionError::MethodCallFailed(error.to_string()))
}

/// The zbus variant `arg` is sent as.
fn to_variant(arg: &DBusArg) -> Result<zbus::Variant<'static>, DbusConnectionError> {
    Ok(match arg {
        DBusArg::Int64(integer) => zbus::Variant::I64(*integer),
        DBusArg::Double(float) => zbus::Variant::F64(*float),
        DBusArg::Str(text) => zbus::Variant::Str(text.clone().into()),
        DBusArg::ObjectPath(path) => {
            let path = zbus::ObjectPath::try_from(path.clone()).map_err(|error| {
                DbusConnectionError::MethodCallFailed(format!(
                    "invalid object path {path:?}: {error}"
                ))
            })?;
            zbus::Variant::ObjectPath(path)
        }
        DBusArg::Variant(inner) => zbus::Variant::Variant(Box::new(to_variant(inner)?)),
    })
}

/// The value a message body of any signature stands for: `Null` for no argument, the argument's
/// own value for one (a variant is unwrapped) and an `Array` of each for several.
///
/// # Errors
///
/// Fails when the bytes of the body do not hold the types its signature declares.
pub(super) fn parse_body(body: &zbus::message::Body) -> zbus::Result<DBusValue> {
    if body.signature() == &zbus::Signature::Unit {
        return Ok(DBusValue::Null);
    }
    let arguments = body.deserialize::<zbus::Structure<'_>>()?.into_fields();
    Ok(match arguments.as_slice() {
        [] => DBusValue::Null,
        [only] => parse_value(only),
        several => DBusValue::Array(several.iter().map(parse_value).collect()),
    })
}

pub(super) fn parse_value(val: &zbus::Variant<'_>) -> DBusValue {
    use zbus::Variant;
    match val {
        Variant::Str(text) => DBusValue::String(text.as_str().to_string()),
        Variant::I16(integer) => DBusValue::Int(i64::from(*integer)),
        Variant::I32(integer) => DBusValue::Int(i64::from(*integer)),
        Variant::I64(integer) => DBusValue::Int(*integer),
        Variant::U16(unsigned) => DBusValue::Int(i64::from(*unsigned)),
        Variant::U32(unsigned) => DBusValue::Int(i64::from(*unsigned)),
        Variant::U64(unsigned) => DBusValue::Int(i64::try_from(*unsigned).unwrap_or(i64::MAX)),
        Variant::F64(float) => DBusValue::Float(*float),
        Variant::Bool(boolean) => DBusValue::Bool(*boolean),
        Variant::ObjectPath(path) => DBusValue::String(path.as_str().to_string()),
        Variant::Array(array) => DBusValue::Array(array.iter().map(parse_value).collect()),
        Variant::Dict(dict) => DBusValue::Dict(parse_string_keyed_entries(dict)),
        Variant::Variant(inner) => parse_value(inner),
        _ => DBusValue::Null,
    }
}

/// The entries of `dict` whose key is a string, each value parsed; other entries are dropped.
fn parse_string_keyed_entries(dict: &zbus::Dict<'_, '_>) -> HashMap<String, DBusValue> {
    dict.iter()
        .filter_map(|(key, value)| match key {
            zbus::Variant::Str(key_str) => Some((key_str.as_str().to_string(), parse_value(value))),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use zbus::Variant;

    use super::{build_body, parse_body, parse_value, to_variant};
    use crate::domain::{DBusArg, DBusValue};

    /// The value of the body of a signal that carries `body`.
    fn body_value<B>(body: &B) -> DBusValue
    where
        B: serde::Serialize + zbus::DynamicType,
    {
        let message = zbus::Message::signal("/a", "a.B", "C").build(body).unwrap();
        parse_body(&message.body()).unwrap()
    }

    #[test]
    fn an_empty_body_is_null() {
        assert_eq!(body_value(&()), DBusValue::Null);
    }

    #[test]
    fn a_bare_argument_is_its_own_value() {
        assert_eq!(body_value(&"text"), DBusValue::String("text".to_string()));
        assert_eq!(body_value(&(7_u32,)), DBusValue::Int(7));
    }

    #[test]
    fn a_variant_body_is_unwrapped() {
        assert_eq!(
            body_value(&Variant::from("text")),
            DBusValue::String("text".to_string())
        );
    }

    #[test]
    fn several_arguments_become_an_array_in_order() {
        assert_eq!(
            body_value(&("one", 2_i32)),
            DBusValue::Array(vec![
                DBusValue::String("one".to_string()),
                DBusValue::Int(2)
            ])
        );
    }

    #[test]
    fn every_integer_width_becomes_an_int() {
        let parsed = [
            Variant::from(-3_i16),
            Variant::from(-4_i32),
            Variant::from(-5_i64),
            Variant::from(6_u16),
            Variant::from(7_u32),
            Variant::from(8_u64),
        ]
        .iter()
        .map(parse_value)
        .collect::<Vec<_>>();
        assert_eq!(parsed, [-3, -4, -5, 6, 7, 8].map(DBusValue::Int).to_vec());
    }

    #[test]
    fn a_u64_beyond_i64_saturates_at_the_largest_int() {
        assert_eq!(
            parse_value(&Variant::from(u64::MAX)),
            DBusValue::Int(i64::MAX)
        );
    }

    #[test]
    fn strings_floats_and_bools_keep_their_kind() {
        assert_eq!(
            parse_value(&Variant::from("text")),
            DBusValue::String("text".to_string())
        );
        assert_eq!(parse_value(&Variant::from(1.5_f64)), DBusValue::Float(1.5));
        assert_eq!(parse_value(&Variant::from(true)), DBusValue::Bool(true));
    }

    #[test]
    fn an_array_keeps_its_items_in_order() {
        assert_eq!(
            parse_value(&Variant::from(vec![2_i32, 1])),
            DBusValue::Array(vec![DBusValue::Int(2), DBusValue::Int(1)])
        );
    }

    #[test]
    fn a_dict_keeps_its_string_keyed_entries() {
        let dict = HashMap::from([("one".to_string(), 1_i32), ("two".to_string(), 2)]);
        assert_eq!(
            parse_value(&Variant::from(dict)),
            DBusValue::Dict(HashMap::from([
                ("one".to_string(), DBusValue::Int(1)),
                ("two".to_string(), DBusValue::Int(2)),
            ]))
        );
    }

    #[test]
    fn a_dict_drops_the_entries_whose_key_is_not_a_string() {
        let dict = HashMap::from([(1_i32, "one".to_string())]);
        assert_eq!(
            parse_value(&Variant::from(dict)),
            DBusValue::Dict(HashMap::new())
        );
    }

    #[test]
    fn a_nested_variant_is_unwrapped() {
        let nested = Variant::Variant(Box::new(Variant::from(9_u32)));
        assert_eq!(parse_value(&nested), DBusValue::Int(9));
    }

    #[test]
    fn an_object_path_becomes_its_text() {
        let path = zbus::ObjectPath::try_from("/org/example/One").unwrap();
        assert_eq!(
            parse_value(&Variant::from(path)),
            DBusValue::String("/org/example/One".to_string())
        );
    }

    #[test]
    fn an_unsupported_kind_becomes_null() {
        assert_eq!(parse_value(&Variant::from(5_u8)), DBusValue::Null);
    }

    #[test]
    fn each_argument_becomes_the_variant_of_its_type() {
        assert_eq!(to_variant(&DBusArg::Int64(-4)).unwrap(), Variant::I64(-4));
        assert_eq!(
            to_variant(&DBusArg::Double(0.5)).unwrap(),
            Variant::F64(0.5)
        );
        assert_eq!(
            to_variant(&DBusArg::Str("text".to_string())).unwrap(),
            Variant::from("text")
        );
        let path = zbus::ObjectPath::try_from("/org/example/One").unwrap();
        assert_eq!(
            to_variant(&DBusArg::ObjectPath("/org/example/One".to_string())).unwrap(),
            Variant::from(path)
        );
    }

    #[test]
    fn a_variant_argument_wraps_its_inner_argument() {
        let wrapped = DBusArg::Variant(Box::new(DBusArg::Double(0.4)));
        assert_eq!(
            to_variant(&wrapped).unwrap(),
            Variant::Variant(Box::new(Variant::F64(0.4)))
        );
    }

    #[test]
    fn a_bad_object_path_fails_the_call_before_it_is_sent() {
        let error = to_variant(&DBusArg::ObjectPath("not a path".to_string())).unwrap_err();
        assert!(error.to_string().contains("invalid object path"), "{error}");
        assert!(build_body(&[DBusArg::ObjectPath(String::new())]).is_err());
    }

    #[test]
    fn the_body_carries_the_arguments_in_order() {
        let args = [
            DBusArg::Str("a".to_string()),
            DBusArg::Int64(2),
            DBusArg::Variant(Box::new(DBusArg::Double(1.5))),
        ];
        let body = build_body(&args).unwrap();
        let message = zbus::Message::signal("/a", "a.B", "C")
            .build(&body)
            .unwrap();
        assert_eq!(
            parse_body(&message.body()).unwrap(),
            DBusValue::Array(vec![
                DBusValue::String("a".to_string()),
                DBusValue::Int(2),
                DBusValue::Float(1.5),
            ])
        );
    }
}
