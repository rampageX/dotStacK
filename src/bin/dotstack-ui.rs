#![cfg_attr(windows, windows_subsystem="windows")]
#[cfg(windows)]
#[path="../ui_bridge.rs"]
mod bridge;
#[cfg(windows)]
extern "C" {fn stack_cui_run()->i32;}
#[cfg(windows)]
fn main(){if std::env::args().any(|a|a=="--preview-selftest"){std::process::exit(bridge::selftest());}let rc=unsafe{stack_cui_run()};bridge::shutdown();if rc!=0{std::process::exit(rc);}}
#[cfg(not(windows))]
fn main(){eprintln!("dotStacK UI requires Windows");}
