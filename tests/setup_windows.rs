//! Runs the real `ssh` in a console of its own.
#![cfg(windows)]

use std::path::Path;

use taskfactory::setup::Setup;

#[test]
fn says_that_the_host_cannot_be_reached() {
    let setup = Setup::new(Some("host.invalid".into()), true);

    let error = setup.open(Path::new("unused")).unwrap_err().to_string();

    assert!(error.contains("ssh host.invalid"), "{error}");
}
