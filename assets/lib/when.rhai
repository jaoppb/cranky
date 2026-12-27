// When a notification arrived, written by the rules of a `time_format` option: the first rule
// that matches wins, and the default rules stand after the user's, for what none of them matches.

fn defaults() {
    [
        #{ days: 0, format: "%H:%M" },
        #{ days: 1, format: "yesterday %H:%M" },
        #{ format: "%d/%m" }
    ]
}

// The seconds of a duration such as `90m`, or `()` for anything else.
fn seconds(text) {
    if type_of(text) != "string" || text.len() < 2 { return (); }
    let digits = text.sub_string(0, text.len() - 1);
    for letter in digits {
        if letter < '0' || letter > '9' { return (); }
    }
    let unit = text.sub_string(text.len() - 1);
    let size = if unit == "s" { 1 } else if unit == "m" { 60 } else if unit == "h" { 3600 } else if unit == "d" { 86400 } else { return (); };
    parse_int(digits) * size
}

// The rule `value` states, or `()` when it is not one: a key it does not know included.
fn rule_of(value) {
    if type_of(value) != "map" || !("format" in value) || type_of(value.format) != "string" { return (); }
    for key in value.keys() {
        if key != "format" && key != "days" && key != "under" { return (); }
    }
    let rule = #{ format: value.format };
    if "days" in value {
        let days = value.days;
        if !((type_of(days) == "i64" || type_of(days) == "f64") && days >= 0 && days % 1 == 0) { return (); }
        rule.days = days;
    }
    if "under" in value {
        let under = seconds(value.under);
        if under == () { return (); }
        rule.under = under;
    }
    rule
}

// The rules `value` states, a format or a list of rules, followed by the default ones; and
// whether every part of it was taken.
fn rules(value) {
    let stated = if type_of(value) == "string" { [#{ format: value }] } else { value };
    let taken = value == () || type_of(stated) == "array" && !stated.is_empty();
    let rules = [];
    if type_of(stated) == "array" {
        for entry in stated {
            let rule = rule_of(entry);
            if rule == () { taken = false; } else { rules.push(rule); }
        }
    }
    #{ rules: rules + defaults(), taken: taken }
}

// The number of the local day of `unix`, counted so that two days differ by their distance.
fn day_number(sys, unix) {
    let parts = sys.format.time("%Y %m %d", unix).split(" ");
    let year = parse_int(parts[0]);
    let month = parse_int(parts[1]);
    let day = parse_int(parts[2]);
    if month <= 2 {
        year -= 1;
        month += 12;
    }
    365 * year + year / 4 - year / 100 + year / 400 + (153 * (month - 3) + 2) / 5 + day
}

fn age(elapsed) {
    if elapsed < 60 {
        "now"
    } else if elapsed < 3600 {
        (elapsed / 60).to_string() + "m"
    } else if elapsed < 86400 {
        (elapsed / 3600).to_string() + "h"
    } else {
        (elapsed / 86400).to_string() + "d"
    }
}

// The text of the instant `unix`, seen at `now` (both in seconds since the Unix epoch).
fn label(sys, rules, unix, now) {
    let elapsed = if now > unix { now.to_int() - unix.to_int() } else { 0 };
    let days = day_number(sys, now) - day_number(sys, unix);
    for rule in rules {
        if (!("under" in rule) || elapsed < rule.under) && (!("days" in rule) || days <= rule.days) {
            if rule.format == "age" { return age(elapsed); }
            return sys.format.time(rule.format, unix);
        }
    }
    ""
}
