// What a built-in widget says about its options.

// The warning of an option whose value `widget` does not take: it is not `wanted`, so `kept`
// stays. The widget passes it to `sys.log.warn` itself.
fn rejected(widget, name, value, wanted, kept) {
    widget + ": option " + name + " = " + value.to_string() + " is not " + wanted + "; keeping " + kept.to_string()
}
