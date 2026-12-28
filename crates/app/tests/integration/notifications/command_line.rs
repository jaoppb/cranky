//! `cranky notifications` against a running bar: each command, what it prints and how it exits.

use super::client::{Client, NAME, Note};
use super::notify_bar::{ENABLED, QUIET_PROBE, bar_on};
use crate::app::RunningApp;
use crate::cases::{Case, case};
use crate::support::{Context, Outcome, ensure, ensure_eq, within};
use serde_json::Value;
use std::time::Duration;
use zbus::fdo::RequestNameFlags;

/// Text that only a notification of the case holds.
const SECRETS: [&str; 2] = ["zebrasummary", "quokkabody"];

pub(crate) fn cases() -> Vec<Case> {
    vec![
        case!(command_line::do_not_disturb_is_set_flipped_and_read),
        case!(command_line::dismiss_takes_the_newest_or_the_id_and_clear_takes_all),
        case!(command_line::list_prints_a_table_or_the_state_and_logs_no_text),
        case!(command_line::invoke_runs_the_default_action_or_the_named_one),
        case!(command_line::invoke_refuses_what_is_not_there_and_logs_no_key),
        case!(command_line::every_command_fails_while_notifications_are_off),
        case!(command_line::every_command_names_the_daemon_that_has_the_name),
    ]
}

/// What a command ended with: its exit code, stdout and stderr.
struct Ran {
    code: Option<i32>,
    out: String,
    err: String,
}

async fn run(app: &RunningApp, args: &[&str]) -> Outcome<Ran> {
    let args: Vec<&str> = std::iter::once("notifications")
        .chain(args.iter().copied())
        .collect();
    let output = app.output(&args).await?;
    Ok(Ran {
        code: output.status.code(),
        out: String::from_utf8_lossy(&output.stdout).into_owned(),
        err: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

/// Fails unless `args` succeeds and prints `printed`.
pub(crate) async fn prints(app: &RunningApp, args: &[&str], printed: &str) -> Outcome {
    let ran = run(app, args).await?;
    ensure(
        || ran.code == Some(0),
        || format!("{args:?} exited {:?}: {}", ran.code, ran.err),
    )?;
    ensure_eq(&format!("{args:?} printed"), &ran.out.as_str(), &printed)
}

/// Fails unless `args` exits 1 saying `reason`.
async fn refused(app: &RunningApp, args: &[&str], reason: &str) -> Outcome {
    let ran = run(app, args).await?;
    ensure_eq(&format!("the exit of {args:?}"), &ran.code, &Some(1))?;
    ensure(
        || ran.err.contains(reason),
        || format!("{args:?} did not say {reason:?}: {}", ran.err),
    )
}

/// The state `list --json` prints.
async fn listed(app: &RunningApp) -> Outcome<Value> {
    let ran = run(app, &["list", "--json"]).await?;
    ensure(|| ran.code == Some(0), || format!("list: {}", ran.err))?;
    serde_json::from_str(&ran.out).context("list --json is JSON")
}

/// The ids `list --json` prints, newest first.
async fn ids(app: &RunningApp) -> Outcome<Vec<u64>> {
    let state = listed(app).await?;
    let items = state
        .get("items")
        .and_then(Value::as_array)
        .context("items")?;
    Ok(items
        .iter()
        .filter_map(|item| item["id"].as_u64())
        .collect())
}

/// Waits until the service of `app` has the name, which `dnd status` needs.
pub(crate) async fn serving(app: &RunningApp) -> Outcome {
    within("the service to answer", async {
        while !run(app, &["dnd", "status"])
            .await
            .is_ok_and(|ran| ran.code == Some(0))
        {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
}

async fn do_not_disturb_is_set_flipped_and_read() -> Outcome {
    let (_config, app) = bar_on(ENABLED, QUIET_PROBE).await?;
    serving(&app).await?;
    let steps = [
        ("status", "off\n"),
        ("on", "on\n"),
        ("status", "on\n"),
        ("toggle", "off\n"),
        ("toggle", "on\n"),
        ("off", "off\n"),
    ];
    for (verb, printed) in steps {
        prints(&app, &["dnd", verb], printed).await?;
    }
    app.stop_cleanly().await
}

/// Fails unless the next close is `id`, dismissed.
async fn dismissed(client: &mut Client, id: u32) -> Outcome {
    ensure_eq("the close", &client.closed().await?, &(id, 2))
}

async fn dismiss_takes_the_newest_or_the_id_and_clear_takes_all() -> Outcome {
    let mut client = Client::connect().await?;
    let (_config, app) = bar_on(ENABLED, QUIET_PROBE).await?;
    serving(&app).await?;
    let [first, second] = two_sent(&client).await?;
    dismiss_two(&app, &mut client, first).await?;
    clear_the_rest(&app, &mut client, second).await?;
    app.stop_cleanly().await
}

async fn two_sent(client: &Client) -> Outcome<[u32; 2]> {
    let first = client.notify(Note::new("first")).await?;
    let second = client.notify(Note::new("second")).await?;
    Ok([first, second])
}

/// Refuses an unknown id, clears `left`, and finds nothing wrong with an empty list.
async fn clear_the_rest(app: &RunningApp, client: &mut Client, left: u32) -> Outcome {
    refused(
        app,
        &["dismiss", "999"],
        "no open notification has the id 999",
    )
    .await?;
    ensure_eq("what is left", &ids(app).await?, &vec![u64::from(left)])?;
    prints(app, &["clear"], "").await?;
    dismissed(client, left).await?;
    prints(app, &["clear"], "").await?;
    prints(app, &["dismiss"], "").await
}

/// Sends a third entry, dismisses the newest, which it is, then `first` by its id.
async fn dismiss_two(app: &RunningApp, client: &mut Client, first: u32) -> Outcome {
    let third = client.notify(Note::new("third")).await?;
    prints(app, &["dismiss"], "").await?;
    dismissed(client, third).await?;
    prints(app, &["dismiss", &first.to_string()], "").await?;
    dismissed(client, first).await
}

/// Sends the same notification twice, and fails unless the table and the JSON show it once.
async fn listed_once(app: &RunningApp, client: &Client) -> Outcome {
    let [summary, body] = SECRETS;
    client.notify(Note::new(summary).saying(body)).await?;
    client.notify(Note::new(summary).saying(body)).await?;
    let table = format!("ID  APP    URGENCY  SUMMARY\n1   probe  normal   {summary} (x2)\n");
    prints(app, &["list"], &table).await?;
    let state = listed(app).await?;
    let read = state.pointer("/items/0/body").and_then(Value::as_str);
    ensure_eq("the body", &read, &Some(body))
}

/// Fails when the log of the stopped `app` holds any of [`SECRETS`].
fn no_text_logged(app: &RunningApp) -> Outcome {
    let logged = app.logged() + &app.logged_on_disk();
    let leaked = |line: &str| SECRETS.iter().any(|secret| line.contains(secret));
    ensure(
        || !logged.lines().any(leaked),
        || "notification text in the log".to_owned(),
    )
}

async fn list_prints_a_table_or_the_state_and_logs_no_text() -> Outcome {
    let client = Client::connect().await?;
    let (_config, mut app) = bar_on(ENABLED, QUIET_PROBE).await?;
    serving(&app).await?;
    prints(&app, &["list"], "ID  APP  URGENCY  SUMMARY\n").await?;
    listed_once(&app, &client).await?;
    let status = app.stop().await?;
    ensure(|| status.success(), || format!("the stop: {status}"))?;
    no_text_logged(&app)
}

/// Fails unless the client hears `key` of `id` run, with a token before it, and then the close.
async fn ran_action(client: &mut Client, id: u32, key: &str) -> Outcome {
    let (told, ran, token) = client.invoked_with_token().await?;
    ensure_eq("the action", &(told, ran.as_str()), &(id, key))?;
    ensure(|| !token.is_empty(), || "an empty token".to_owned())?;
    dismissed(client, id).await
}

/// Sends two notifications that offer `default` and `reply`.
async fn two_offering(client: &Client) -> Outcome<[u32; 2]> {
    let keys = ["default", "reply"];
    let first = client.notify(Note::new("first").offering(&keys)).await?;
    let second = client.notify(Note::new("second").offering(&keys)).await?;
    Ok([first, second])
}

/// Runs the default action of the newest entry, `second`, and then `reply` of `first`.
async fn runs_both(app: &RunningApp, client: &mut Client, [first, second]: [u32; 2]) -> Outcome {
    prints(app, &["invoke"], "").await?;
    ran_action(client, second, "default").await?;
    prints(app, &["invoke", &first.to_string(), "reply"], "").await?;
    ran_action(client, first, "reply").await
}

async fn invoke_runs_the_default_action_or_the_named_one() -> Outcome {
    let mut client = Client::connect().await?;
    let (_config, app) = bar_on(ENABLED, QUIET_PROBE).await?;
    serving(&app).await?;
    prints(&app, &["invoke"], "").await?;
    let sent = two_offering(&client).await?;
    runs_both(&app, &mut client, sent).await?;
    app.stop_cleanly().await
}

/// A key that only a command of the case holds.
const KEY: &str = "narwhalkey";

/// Fails unless each thing `id`, which offers `reply` alone, does not have is refused.
async fn refuses_what_it_lacks(app: &RunningApp, id: u32) -> Outcome {
    let id = id.to_string();
    let no_default = format!("notification {id} has no default action");
    let no_such = format!("notification {id} has no such action");
    refused(app, &["invoke"], &no_default).await?;
    refused(app, &["invoke", &id], &no_default).await?;
    refused(app, &["invoke", &id, KEY], &no_such).await?;
    let unknown = "no open notification has the id 999";
    refused(app, &["invoke", "999"], unknown).await?;
    refused(app, &["invoke", "999", KEY], unknown).await
}

async fn invoke_refuses_what_is_not_there_and_logs_no_key() -> Outcome {
    let client = Client::connect().await?;
    let (_config, mut app) = bar_on(ENABLED, QUIET_PROBE).await?;
    serving(&app).await?;
    let id = client.notify(Note::new("a").offering(&["reply"])).await?;
    refuses_what_it_lacks(&app, id).await?;
    ensure_eq("still listed", &ids(&app).await?, &vec![u64::from(id)])?;
    let status = app.stop().await?;
    ensure(|| status.success(), || format!("the stop: {status}"))?;
    let logged = app.logged() + &app.logged_on_disk();
    ensure(|| !logged.contains(KEY), || "a key in the log".to_owned())
}

/// Every command there is, as `cranky notifications` takes them.
const COMMANDS: [&[&str]; 9] = [
    &["dnd", "on"],
    &["dnd", "off"],
    &["dnd", "toggle"],
    &["dnd", "status"],
    &["dismiss"],
    &["clear"],
    &["list"],
    &["invoke"],
    &["invoke", "7", "reply"],
];

async fn every_command_fails_while_notifications_are_off() -> Outcome {
    let (_config, app) = bar_on("", QUIET_PROBE).await?;
    for args in COMMANDS {
        refused(&app, args, "[notifications] enabled is off").await?;
    }
    app.stop_cleanly().await
}

async fn every_command_names_the_daemon_that_has_the_name() -> Outcome {
    let other = Client::connect().await?;
    other
        .connection()
        .request_name_with_flags(NAME, RequestNameFlags::empty())
        .await
        .context("own the name first")?;
    let (_config, app) = bar_on(ENABLED, QUIET_PROBE).await?;
    let named = format!("(pid {}, ", std::process::id());
    within("the service to name the owner", async {
        while !run(&app, &["list"])
            .await
            .is_ok_and(|ran| ran.err.contains(&named))
        {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await?;
    for args in COMMANDS {
        refused(&app, args, &named).await?;
    }
    app.stop_cleanly().await
}
