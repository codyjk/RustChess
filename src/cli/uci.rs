//! UCI command: runs the Universal Chess Interface protocol on stdin and stdout.

use anyhow::Result;
use chess::uci::UciProtocol;

// Options for `uci`. The command has no options.
#[derive(clap::Args)]
pub(crate) struct UciArgs {}

impl UciArgs {
    pub(crate) fn run(self) -> Result<()> {
        UciProtocol::new().run();
        Ok(())
    }
}
