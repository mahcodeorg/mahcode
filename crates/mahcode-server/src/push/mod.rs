//! Push notifications of the daemon: registered devices, their routes, what
//! triggers a push and its delivery through the relay.

pub(crate) mod db;
pub(crate) mod delivery;
mod notice_rules;
pub(crate) mod notifier;
pub(crate) mod routes;

#[cfg(test)]
mod db_tests;
#[cfg(test)]
mod delivery_tests;
#[cfg(test)]
mod notifier_tests;
#[cfg(test)]
mod notifier_waiting_tests;
#[cfg(test)]
mod routes_tests;
#[cfg(test)]
pub(crate) mod test_support;
