//! The claim on the notification name: asked for in the bus's queue, then followed by who owns
//! it, so Cranky takes it whenever it is free and never pushes an owner out.
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_stream::StreamExt;
use zbus::Connection;
use zbus::fdo::{
    DBusProxy, NameOwnerChanged, NameOwnerChangedStream, RequestNameFlags, RequestNameReply,
};
use zbus::names::{BusName, WellKnownName};

use super::NAME;
use crate::ports::{BusEvent, Owner, Ownership};

/// Asks for the name without waiting for it, and returns the task that reports who has it, now
/// and after each change, to `events`.
pub(super) async fn claim(
    connection: &Connection,
    events: mpsc::Sender<BusEvent>,
) -> zbus::Result<JoinHandle<()>> {
    let bus = DBusProxy::new(connection).await?;
    // Watched before the name is asked for, so no change falls in between.
    let changes = bus
        .receive_name_owner_changed_with_args(&[(0, NAME)])
        .await?;
    let reply = request(&bus).await?;
    let follower = Follower {
        own: connection.unique_name().map(ToString::to_string),
        bus,
        events,
    };
    Ok(tokio::spawn(follower.follow(reply, changes)))
}

/// Asks for the name, letting another daemon that asks to replace Cranky have it, and staying in
/// the queue for it otherwise.
async fn request(bus: &DBusProxy<'_>) -> zbus::Result<RequestNameReply> {
    let name = WellKnownName::from_static_str(NAME)?;
    let flags = RequestNameFlags::ALLOW_REPLACEMENT;
    Ok(bus.request_name(name, flags).await?)
}

/// What follows the owner of the name on one connection.
struct Follower {
    bus: DBusProxy<'static>,
    own: Option<String>,
    events: mpsc::Sender<BusEvent>,
}

impl Follower {
    async fn follow(self, reply: RequestNameReply, mut changes: NameOwnerChangedStream) {
        self.first(reply).await;
        while let Some(change) = changes.next().await {
            self.heard(&change).await;
        }
    }

    async fn heard(&self, change: &NameOwnerChanged) {
        if let Ok(args) = change.args() {
            let owner = args.new_owner().as_ref().map(ToString::to_string);
            self.changed(owner).await;
        }
    }

    /// Reports who has the name as the request found it.
    async fn first(&self, reply: RequestNameReply) {
        match reply {
            RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner => {
                self.report(Ownership::Ours).await;
            }
            RequestNameReply::InQueue | RequestNameReply::Exists => self.ask_who().await,
        }
    }

    async fn changed(&self, owner: Option<String>) {
        match owner.filter(|owner| !owner.is_empty()) {
            Some(owner) if Some(&owner) == self.own.as_ref() => {
                self.report(Ownership::Ours).await;
            }
            Some(owner) => self.report_other(owner).await,
            // Nobody has it, so Cranky is not in the queue: ask again.
            None => self.ask_again().await,
        }
    }

    async fn ask_again(&self) {
        if let Err(error) = request(&self.bus).await {
            log_not_asked(&error);
        }
    }

    async fn ask_who(&self) {
        let Ok(name) = BusName::try_from(NAME) else {
            return;
        };
        // An owner that left already is reported by the change that follows.
        if let Ok(owner) = self.bus.get_name_owner(name).await {
            self.report_other(owner.to_string()).await;
        }
    }

    async fn report_other(&self, unique_name: String) {
        let pid = self.pid_of(&unique_name).await;
        let process = pid.and_then(process_name);
        self.report(Ownership::HeldBy(Owner::new(unique_name, pid, process)))
            .await;
    }

    async fn pid_of(&self, unique_name: &str) -> Option<u32> {
        let name = BusName::try_from(unique_name).ok()?;
        self.bus.get_connection_unix_process_id(name).await.ok()
    }

    async fn report(&self, ownership: Ownership) {
        // The session that would read it is gone when this fails.
        let _ = self.events.send(BusEvent::Name(ownership)).await;
    }
}

/// The name the kernel has for the process `pid`.
fn process_name(pid: u32) -> Option<String> {
    let comm = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
    Some(comm.trim_end().to_owned()).filter(|name| !name.is_empty())
}

/// Logs that the free name could not be asked for.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_not_asked(error: &zbus::Error) {
    tracing::warn!("The notification name could not be asked for again: {error}");
}

#[cfg(test)]
mod tests {
    use super::process_name;

    #[test]
    fn test_a_process_is_named_as_the_kernel_names_it() {
        let own = std::process::id();
        let comm = std::fs::read_to_string("/proc/self/comm").unwrap();
        assert_eq!(process_name(own).as_deref(), Some(comm.trim_end()));
        assert_eq!(process_name(0), None);
    }
}
