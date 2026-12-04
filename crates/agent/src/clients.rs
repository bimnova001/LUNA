//! Registry of persistent subscription clients for pushed events.

use bim_ipc::Event;
use std::sync::mpsc::Sender;

#[derive(Default)]
pub struct ClientRegistry {
    sinks: Vec<Sender<Event>>,
}

impl ClientRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a subscribed connection; returns its slot.
    pub fn register(&mut self, sink: Sender<Event>) -> usize {
        self.sinks.push(sink);
        self.sinks.len() - 1
    }

    /// Remove a subscribed connection by its `register` id.
    pub fn unregister(&mut self, id: usize) {
        if id < self.sinks.len() {
            self.sinks.remove(id);
        }
    }

    /// Forward `events` to every live subscriber; drop subscribers whose
    /// channel is disconnected (client gone). Returns how many remain.
    pub fn broadcast(&mut self, events: &[Event]) -> usize {
        // Prune disconnected + on any send failure, even when `events` is empty.
        self.sinks
            .retain(|sink| events.iter().all(|event| sink.send(event.clone()).is_ok()));
        self.sinks.len()
    }

    pub fn len(&self) -> usize {
        self.sinks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sinks.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bim_ipc::{AgentStateDto, Event};
    use std::sync::mpsc::channel;

    fn ev() -> Event {
        Event::StateChanged(AgentStateDto::default())
    }

    #[test]
    fn broadcast_reaches_all_and_drops_dead() {
        let (a, ra) = channel();
        let (b, rb) = channel();
        let mut reg = ClientRegistry::new();
        reg.register(a);
        reg.register(b);
        assert_eq!(reg.len(), 2);

        assert_eq!(reg.broadcast(&[ev()]), 2);
        assert!(ra.try_recv().is_ok());
        assert!(rb.try_recv().is_ok());

        drop(ra); // dead client
        assert_eq!(reg.broadcast(&[ev()]), 1, "dead subscriber is dropped");
        assert!(rb.try_recv().is_ok());
    }
}

