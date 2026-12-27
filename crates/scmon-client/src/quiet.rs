//! An HTTP agent that gives up on a connection nothing arrives on for a while. ureq's own
//! timeouts count the whole answer, which a stream never finishes.

use std::time::Duration;

use ureq::Error;
use ureq::config::Config;
use ureq::unversioned::resolver::DefaultResolver;
use ureq::unversioned::transport::{
    Buffers, ConnectionDetails, Connector, DefaultConnector, NextTimeout, Transport, time,
};

/// An agent whose connections fail after `limit` without a byte from the server.
pub fn agent(config: Config, limit: Duration) -> ureq::Agent {
    let connector = DefaultConnector::new().chain(Limit(limit));
    ureq::Agent::with_parts(config, connector, DefaultResolver::default())
}

#[derive(Debug)]
struct Limit(Duration);

impl<In: Transport> Connector<In> for Limit {
    type Out = Limited<In>;

    fn connect(
        &self,
        _: &ConnectionDetails,
        chained: Option<In>,
    ) -> Result<Option<Self::Out>, Error> {
        Ok(chained.map(|inner| Limited {
            inner,
            limit: time::Duration::Exact(self.0),
        }))
    }
}

#[derive(Debug)]
struct Limited<T> {
    inner: T,
    limit: time::Duration,
}

impl<T: Transport> Transport for Limited<T> {
    fn buffers(&mut self) -> &mut dyn Buffers {
        self.inner.buffers()
    }

    fn transmit_output(&mut self, amount: usize, timeout: NextTimeout) -> Result<(), Error> {
        self.inner.transmit_output(amount, timeout)
    }

    fn await_input(&mut self, mut timeout: NextTimeout) -> Result<bool, Error> {
        timeout.after = timeout.after.min(self.limit);
        self.inner.await_input(timeout)
    }

    fn is_open(&mut self) -> bool {
        self.inner.is_open()
    }

    fn is_tls(&self) -> bool {
        self.inner.is_tls()
    }
}
