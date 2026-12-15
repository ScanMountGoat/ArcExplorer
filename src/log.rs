use async_channel::Sender;
use tracing::{Level, level_filters::LevelFilter};
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::{
    Layer, filter::Targets, fmt::MakeWriter, layer::SubscriberExt, util::SubscriberInitExt,
};

use crate::app::application_directory;

// Store formatted log messages using the formatting from tracing_subscriber::fmt.
#[derive(Clone)]
struct AppLogger {
    tx: Sender<String>,
}

impl std::io::Write for AppLogger {
    // TODO: Should this push on dropping the writer instead?
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let message = String::from_utf8_lossy(buf).trim().to_string();
        if !message.is_empty() {
            // TODO: send or try_send?
            let _ = self.tx.try_send(message);
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for AppLogger {
    type Writer = Self;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

pub fn initialize_logging(tx: Sender<String>) -> WorkerGuard {
    // Log everything to the console during development.
    let console_layer = tracing_subscriber::fmt::layer().with_filter(LevelFilter::WARN);

    // Only display information relevant to the user in the app itself.
    let app_layer = tracing_subscriber::fmt::layer()
        .with_ansi(false)
        .without_time()
        .with_target(false)
        .with_writer(AppLogger { tx }.make_writer())
        .with_filter(Targets::new().with_target(env!("CARGO_CRATE_NAME"), Level::ERROR));

    // Log more detailed application logs to the log file.
    let appender = tracing_appender::rolling::never(application_directory(), "log.txt");
    let (non_blocking_appender, guard) = tracing_appender::non_blocking(appender);
    let filter = Targets::new().with_target(env!("CARGO_CRATE_NAME"), Level::INFO);
    let file_layer = tracing_subscriber::fmt::layer()
        .with_writer(non_blocking_appender)
        .with_ansi(false)
        .with_filter(filter);

    tracing_subscriber::registry()
        .with(app_layer)
        .with(console_layer)
        .with(file_layer)
        .init();

    guard
}
