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

// The button that runs `action` of the notification `id`. The spaces of its label do not break,
// so that it is cut where the button ends and not after a word.
fn button(ui, sys, id, action) {
    let label = sys.format.upper(action.label);
    label.replace(" ", "\u00a0");
    ui.flex(#{
        class: "button text action",
        on_click: #{ left: ui.action.notifications("invoke", id, action.key) },
        children: [ui.text(label)]
    })
}

// The row of `item`'s actions but the default one, or `()` when none has a label. Three are
// buttons; the rest are only counted.
fn actions(ui, sys, item) {
    let children = [];
    let more = 0;
    for action in item.actions {
        if action.key != "default" && action.label != "" {
            if children.len() < 3 {
                children.push(button(ui, sys, item.id, action));
            } else {
                more += 1;
            }
        }
    }
    if more > 0 {
        children.push(ui.flex(#{ class: "button text disabled", children: [ui.text("+" + more)] }));
    }
    if !children.is_empty() {
        ui.flex(#{ class: "actions", children: children })
    }
}

// The heading band of `item`: the app, how often it came, `time`, and the nodes of `extra`. The
// app's icon goes before its name when the large picture is taken by the content.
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
    let icon = if item.image != () && item.icon != () {
        ui.image(#{ class: "app-icon", src: item.icon })
    } else {
        ()
    };
    parts::band(ui, title, trailing + extra, icon)
}

// The title and the text of `item`, beside its picture when it has one: the content picture,
// else the app's icon.
fn words(ui, item) {
    let lines = [ui.text(#{ class: "summary", text: item.summary })];
    if item.body != "" {
        lines.push(ui.text(#{ class: "message", text: item.body }));
    }
    let picture = if item.image != () { item.image } else { item.icon };
    if picture == () {
        return lines;
    }
    let image = ui.image(#{ class: "picture", src: picture });
    let column = ui.flex(#{ class: "words", children: lines });
    [ui.flex(#{ class: "picture-row", children: [image, column] })]
}

// The body of `item`: its picture, title and text, its progress and its buttons.
fn content(ui, sys, item) {
    let children = words(ui, item);
    if "value" in item && item.value != () {
        children.push(ui.progress(#{ value: item.value / 100.0 }));
    }
    let row = actions(ui, sys, item);
    if row != () {
        children.push(row);
    }
    ui.flex(#{ class: "body", children: children })
}
