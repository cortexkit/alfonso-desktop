//! The client driving a stand-in renderer whose answers each test scripts:
//! how it is started, how every reply is checked, and how requests from
//! several previews share the renderers.

mod launch;
mod queue;
mod replies;
mod support;
mod trace;
