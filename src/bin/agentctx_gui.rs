#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> anyhow::Result<()> {
    let result = agentctx::ui::run_gui();
    // Release builds have no console on Windows, so a startup failure would otherwise be invisible.
    #[cfg(windows)]
    if let Err(err) = &result {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("AgentCTX")
            .set_description(format!("{err:#}"))
            .show();
    }
    result
}
