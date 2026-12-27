// One notification as the built-in toasts and list draw it, and the options the two share.
import "options" as option_text;
import "parts" as parts;
import "when" as when;

// The `limit` and the `time_format` rules of `options`, and what to warn about them.
fn settings(module_name, options) {
    let warnings = [];
    let limit = 5;
    if "limit" in options {
        let wanted = options["limit"];
        if (type_of(wanted) == "i64" || type_of(wanted) == "f64") && wanted >= 1 && wanted % 1 == 0 {
            limit = wanted.to_int();
        } else {
            warnings.push(option_text::rejected(module_name, "limit", wanted, "a whole number from 1", limit));
        }
    }
    let format = if "time_format" in options { options["time_format"] } else { () };
    let parsed = when::rules(format);
    if !parsed.taken {
        warnings.push(option_text::rejected(module_name, "time_format", format, "a format or a list of rules", "the default for the rest"));
    }
    #{ limit: limit, rules: parsed.rules, warnings: warnings }
}

// `text` with its ASCII letters in capitals, as Lua's `string.upper` writes them.
fn ascii_upper(text) {
    let capitals = "";
    for letter in text {
        capitals += if letter >= 'a' && letter <= 'z' { letter.to_upper() } else { letter };
    }
    capitals
}

// The action a click on `item` runs, or `()` when its app offered none.
fn default_action(item) {
    for action in item.actions {
        if action.key == "default" { return action; }
    }
}

// The heading band of `item`: the app, how often it came, `time`, and the nodes of `extra`.
fn band(ui, sys, item, time, extra) {
    let app = if item.app != "" { item.app } else { "notification" };
    let title = ascii_upper(sys.format.truncate(app, 20));
    if item.urgency == "critical" {
        title = "! URGENT · " + title;
    }
    let trailing = [ui.text(#{ class: "time", text: time })];
    if item.count > 1 {
        trailing.insert(0, ui.text(#{ class: "count", text: "x" + item.count }));
    }
    parts::band(ui, title, trailing + extra)
}

// The body of `item`: its title, its text and its progress.
fn content(ui, item) {
    let children = [ui.text(#{ class: "summary", text: item.summary })];
    if item.body != "" {
        children.push(ui.text(#{ class: "message", text: item.body }));
    }
    if "value" in item && item.value != () {
        children.push(ui.progress(#{ value: item.value / 100.0 }));
    }
    ui.flex(#{ class: "body", children: children })
}
