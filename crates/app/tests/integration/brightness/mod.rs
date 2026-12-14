//! The login manager writer (`crates/features/brightness/`) against a fake `login1` on the
//! private bus, which stands in for the system bus.

use crate::cases::{Case, case};
use crate::support::{Context, Outcome, ensure, ensure_eq};
use cranky_brightness::adapters::Login1Writer;
use cranky_brightness::ports::BacklightWriter;
use futures_util::StreamExt;
use std::sync::{Arc, Mutex};

const NAME: &str = "org.freedesktop.login1";

pub(crate) fn cases() -> Vec<Case> {
    vec![
        case!(brightness::sets_the_backlight_through_login1),
        case!(brightness::reports_a_refusal_of_login1),
    ]
}

/// What the fake session was asked: the subsystem, the device and the level.
type Calls = Arc<Mutex<Vec<(String, String, u32)>>>;

/// Whether the fake session accepts the calls.
#[derive(Clone, Copy)]
enum Session {
    Accepts,
    Refuses,
}

/// A session that records every `SetBrightness` it is asked and answers it, as its own task.
async fn serve(connection: zbus::Connection, calls: Calls, session: Session) {
    let mut messages = zbus::MessageStream::from(&connection);
    while let Some(Ok(message)) = messages.next().await {
        let header = message.header();
        if header.member().map(zbus::names::MemberName::as_str) != Some("SetBrightness") {
            continue;
        }
        let Ok(call) = message.body().deserialize::<(String, String, u32)>() else {
            continue;
        };
        if let Ok(mut recorded) = calls.lock() {
            recorded.push(call);
        }
        let _ = answer(&connection, &header, session).await;
    }
}

/// Replies to the call of `header` as `session` does.
async fn answer(
    connection: &zbus::Connection,
    header: &zbus::message::Header<'_>,
    session: Session,
) -> zbus::Result<()> {
    match session {
        Session::Accepts => connection.reply(header, &()).await.map(drop),
        Session::Refuses => connection
            .reply_error(
                header,
                "org.freedesktop.DBus.Error.AccessDenied",
                &"not in a session",
            )
            .await
            .map(drop),
    }
}

/// A fake session on the private bus and a writer that talks to it over a connection of its own.
async fn fake_login1(session: Session) -> Outcome<(zbus::Connection, Login1Writer, Calls)> {
    let calls = Calls::default();
    let service = zbus::connection::Builder::session()
        .name(NAME)
        .build()
        .await
        .context("login1: connect the fake")?;
    tokio::spawn(serve(service.clone(), calls.clone(), session));
    let client = zbus::Connection::session()
        .await
        .context("login1: connect the writer")?;
    Ok((service, Login1Writer::over(client, NAME), calls))
}

async fn sets_the_backlight_through_login1() -> Outcome {
    let (_service, writer, calls) = fake_login1(Session::Accepts).await?;

    writer
        .write("intel_backlight", 480)
        .await
        .context("write through login1")?;

    let calls = calls
        .lock()
        .map_err(|_| "poisoned".to_string())
        .context("the calls")?;
    ensure_eq(
        "the call",
        &*calls,
        &vec![("backlight".to_string(), "intel_backlight".to_string(), 480)],
    )
}

async fn reports_a_refusal_of_login1() -> Outcome {
    let (_service, writer, _calls) = fake_login1(Session::Refuses).await?;

    let refused = writer.write("intel_backlight", 480).await;

    ensure(
        || refused.is_err(),
        || "a refused SetBrightness reported success".to_string(),
    )
}
