mod app;
mod core;
mod database;
mod device;
mod library;
mod media;
mod sync;
mod ui;

use adw::prelude::*;

fn main() -> gtk::glib::ExitCode {
    env_logger::init();
    let application = adw::Application::builder()
        .application_id("io.github.openpod.Manager")
        .build();
    application.connect_activate(ui::window::build);
    application.run()
}
