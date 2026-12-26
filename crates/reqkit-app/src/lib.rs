#![cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code))]

mod edits;
mod engine;
mod forms;
mod grpc;
mod runner;
mod settings;
mod socket;
mod source;
mod transfer;
mod ui;
mod viewer;
mod workspace;

#[cfg(target_os = "android")]
mod android;
#[cfg(any(target_os = "android", target_os = "ios"))]
mod display;
#[cfg(target_os = "ios")]
mod ios;

#[cfg(test)]
mod tests;
