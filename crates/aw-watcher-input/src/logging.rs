/// Small stderr logger matching the shape of Python `logging.basicConfig`:
/// `LEVEL:aw_watcher_input.main:message`. Upstream aw-watcher-input does not
/// write log files and exposes no verbosity flag.
pub struct Logger;

impl Logger {
    pub fn new() -> Self {
        Self
    }

    pub fn info(&self, message: &str) {
        eprintln!("INFO:aw_watcher_input.main:{message}");
    }

    pub fn error(&self, message: &str) {
        eprintln!("ERROR:aw_watcher_input.main:{message}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logger_is_callable() {
        let logger = Logger::new();
        logger.info("test");
        logger.error("test");
    }
}
