// What a built-in module says about its options.

// The warning of an option whose value `module_name` does not take: it is not `wanted`, so `kept`
// stays. The module passes it to `sys.log.warn` itself.
fn rejected(module_name, name, value, wanted, kept) {
    module_name + ": option " + name + " = " + value.to_string() + " is not " + wanted + "; keeping " + kept.to_string()
}
