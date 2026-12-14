use serde::{Deserialize, Serialize};
use std::io::Write;
use std::sync::{Arc, LazyLock};
use tauri::{AppHandle, Emitter};
use regex::{Captures, Regex};
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::Context;
use tracing_subscriber::{Layer, registry::LookupSpan};

static EMAIL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"([A-Za-z0-9._%+-])[A-Za-z0-9._%+-]*@([A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,})")
        .unwrap()
});
static PHONE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\+\d[\d ]{5,}\d").unwrap());
static SECRET_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)(password|passwd|token|secret|authorization|bearer|cookie|session|X-Apple-I-MD-[A-Za-z0-9]+|X-Apple-I-MD|X-Apple-GS-Token)(["']?\s*[:=]\s*)(Some\()?(?:"[^"]*"|'[^']*'|[^\s,;&)]+)"#,
    )
    .unwrap()
});
static BEARER_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(bearer\s+)[A-Za-z0-9._~+/=-]+").unwrap());

/// Masks emails, phone numbers and secret-looking values in a log line.
pub fn redact(line: &str) -> String {
    let out = BEARER_RE.replace_all(line, "${1}***");
    let out = SECRET_RE.replace_all(&out, "${1}${2}${3}***");
    let out = EMAIL_RE.replace_all(&out, "${1}***@${2}");
    let out = PHONE_RE.replace_all(&out, |c: &Captures| {
        let m = &c[0];
        let total = m.chars().filter(|c| c.is_ascii_digit()).count();
        let mut seen = 0;
        m.chars()
            .map(|ch| {
                if ch.is_ascii_digit() {
                    seen += 1;
                    if seen <= total.saturating_sub(3) { '*' } else { ch }
                } else {
                    ch
                }
            })
            .collect::<String>()
    });
    out.into_owned()
}

/// Wraps a log writer so every write is redacted first.
pub struct RedactingMakeWriter<M>(pub M);

pub struct RedactingWriter<W>(W);

impl<'a, M> MakeWriter<'a> for RedactingMakeWriter<M>
where
    M: MakeWriter<'a>,
{
    type Writer = RedactingWriter<M::Writer>;

    fn make_writer(&'a self) -> Self::Writer {
        RedactingWriter(self.0.make_writer())
    }
}

impl<W: Write> Write for RedactingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let text = String::from_utf8_lossy(buf);
        self.0.write_all(redact(&text).as_bytes())?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtendedLogRecord {
    pub level: u8,
    pub message: String,
    pub target: Option<String>,
    pub timestamp: String,
}

pub struct FrontendLoggingLayer {
    app_handle: Arc<AppHandle>,
}

impl FrontendLoggingLayer {
    pub fn new(app_handle: AppHandle) -> Self {
        Self {
            app_handle: Arc::new(app_handle),
        }
    }
}

impl<S> Layer<S> for FrontendLoggingLayer
where
    S: tracing::Subscriber + for<'a> LookupSpan<'a>,
{
    fn on_event(&self, event: &tracing::Event<'_>, _ctx: Context<'_, S>) {
        use tracing::field::Visit;

        let metadata = event.metadata();
        let level = match *metadata.level() {
            tracing::Level::TRACE => 1u8,
            tracing::Level::DEBUG => 2u8,
            tracing::Level::INFO => 3u8,
            tracing::Level::WARN => 4u8,
            tracing::Level::ERROR => 5u8,
        };

        let target = metadata.target().to_string();

        struct EventVisitor {
            message: String,
            fields: Vec<String>,
        }

        impl EventVisitor {
            fn push_field(&mut self, field: &tracing::field::Field, value: String) {
                if field.name() == "message" {
                    self.message = value;
                } else {
                    self.fields.push(format!("{}={}", field.name(), value));
                }
            }
        }

        impl Visit for EventVisitor {
            fn record_i64(&mut self, field: &tracing::field::Field, value: i64) {
                self.push_field(field, value.to_string());
            }

            fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
                self.push_field(field, value.to_string());
            }

            fn record_bool(&mut self, field: &tracing::field::Field, value: bool) {
                self.push_field(field, value.to_string());
            }

            fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
                self.push_field(field, value.to_string());
            }

            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                self.push_field(field, format!("{:?}", value));
            }
        }

        let mut visitor = EventVisitor {
            message: String::new(),
            fields: Vec::new(),
        };
        event.record(&mut visitor);

        let message = if visitor.fields.is_empty() {
            visitor.message
        } else {
            format!("{} ({})", visitor.message, visitor.fields.join(", "))
        };

        let timestamp = chrono::Local::now()
            .format("%Y-%m-%d %H:%M:%S%.3f")
            .to_string();

        let record = ExtendedLogRecord {
            level,
            message: redact(&message),
            target: Some(target),
            timestamp,
        };

        let _ = self.app_handle.emit("log-record", &record);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redact_masks_email() {
        let r = redact("login a.b@x.com ok");
        assert!(r.contains("a***@x.com"), "{r}");
        assert!(!r.contains("a.b@x.com"), "{r}");
    }

    #[test]
    fn redact_masks_phone() {
        assert_eq!(redact("+40 712 345 678"), "+** *** *** 678");
    }

    #[test]
    fn redact_masks_secret_fields() {
        for line in [
            "password=hunter2",
            r#"{"password":"hunter2"}"#,
            "X-Apple-I-MD: abc",
            "X-Apple-I-MD-M: abc",
        ] {
            let r = redact(line);
            assert!(r.contains("***"), "{r}");
            assert!(!r.contains("hunter2") && !r.contains("abc"), "{r}");
        }
    }

    #[test]
    fn redact_leaves_plain_text() {
        assert_eq!(redact("Installing: 40%"), "Installing: 40%");
    }

    #[test]
    fn redact_masks_debug_option() {
        let r = redact(r#"token: Some("abc123")"#);
        assert!(!r.contains("abc123"), "{r}");
    }

    #[test]
    fn redact_masks_quoted_with_spaces() {
        for line in [r#"password="my pass word""#, r#""password": "correct horse""#] {
            let r = redact(line);
            assert!(!r.contains("pass word") && !r.contains("horse") && !r.contains("correct"), "{r}");
        }
    }

    #[test]
    fn redact_masks_bearer() {
        let r = redact("Authorization: Bearer xyz789");
        assert!(!r.contains("xyz789"), "{r}");
    }
}
