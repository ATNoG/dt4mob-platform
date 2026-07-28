use std::net::SocketAddr;
use std::sync::LazyLock;

use prometheus::{
    Encoder, Gauge, Histogram, HistogramOpts, IntCounter, IntCounterVec, Opts, Registry,
    TextEncoder,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tracing::{error, info};

pub static REGISTRY: LazyLock<Registry> = LazyLock::new(Registry::new);

// --- Kafka ---
pub static KAFKA_MESSAGES_RECEIVED: LazyLock<IntCounter> = LazyLock::new(|| {
    IntCounter::with_opts(Opts::new(
        "kafka_messages_received_total",
        "Total Kafka messages received",
    ))
    .expect("metric kafka_messages_received_total")
});

pub static KAFKA_PARSE_ERRORS: LazyLock<IntCounter> = LazyLock::new(|| {
    IntCounter::with_opts(Opts::new(
        "kafka_message_parse_errors_total",
        "Messages that failed parsing",
    ))
    .expect("metric kafka_message_parse_errors_total")
});

pub static KAFKA_PROCESS_DURATION: LazyLock<Histogram> = LazyLock::new(|| {
    Histogram::with_opts(
        HistogramOpts::new(
            "kafka_message_process_duration_seconds",
            "Time per message (receive to channel send)",
        )
        .buckets(vec![
            0.0001, 0.0005, 0.001, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0,
        ]),
    )
    .expect("metric kafka_message_process_duration_seconds")
});

// --- Batch writer ---
pub static BATCH_EVENTS_SENT: LazyLock<IntCounter> = LazyLock::new(|| {
    IntCounter::with_opts(Opts::new(
        "batch_events_sent_total",
        "Events sent to batch channel",
    ))
    .expect("metric batch_events_sent_total")
});

pub static BATCH_CHANNEL_FULL_DROPPED: LazyLock<IntCounter> = LazyLock::new(|| {
    IntCounter::with_opts(Opts::new(
        "batch_channel_full_dropped_total",
        "Events dropped due to full channel",
    ))
    .expect("metric batch_channel_full_dropped_total")
});

pub static BATCH_BUFFER_SIZE: LazyLock<Gauge> = LazyLock::new(|| {
    Gauge::with_opts(Opts::new(
        "batch_buffer_size",
        "Current buffer size in batch writer",
    ))
    .expect("metric batch_buffer_size")
});

pub static BATCH_FLUSHES: LazyLock<IntCounter> = LazyLock::new(|| {
    IntCounter::with_opts(Opts::new(
        "batch_flushes_total",
        "Number of flush operations",
    ))
    .expect("metric batch_flushes_total")
});

pub static BATCH_FLUSH_EVENTS: LazyLock<IntCounter> = LazyLock::new(|| {
    IntCounter::with_opts(Opts::new(
        "batch_flush_events_total",
        "Total events written in flushes",
    ))
    .expect("metric batch_flush_events_total")
});

pub static BATCH_FLUSH_DURATION: LazyLock<Histogram> = LazyLock::new(|| {
    Histogram::with_opts(
        HistogramOpts::new(
            "batch_flush_duration_seconds",
            "Time per flush",
        )
        .buckets(vec![
            0.001, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0,
        ]),
    )
    .expect("metric batch_flush_duration_seconds")
});

pub static BATCH_FLUSH_ERRORS: LazyLock<IntCounter> = LazyLock::new(|| {
    IntCounter::with_opts(Opts::new(
        "batch_flush_errors_total",
        "Failed flush attempts",
    ))
    .expect("metric batch_flush_errors_total")
});

pub static BATCH_FLUSH_RETRIES: LazyLock<IntCounter> = LazyLock::new(|| {
    IntCounter::with_opts(Opts::new(
        "batch_flush_retries_total",
        "Retry attempts on flush",
    ))
    .expect("metric batch_flush_retries_total")
});

// --- Database ---
pub static DB_WRITE_DURATION: LazyLock<Histogram> = LazyLock::new(|| {
    Histogram::with_opts(
        HistogramOpts::new("db_write_duration_seconds", "Batch INSERT latency").buckets(vec![
            0.001, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0,
        ]),
    )
    .expect("metric db_write_duration_seconds")
});

// --- Application ---
pub static APP_UP: LazyLock<Gauge> =
    LazyLock::new(|| Gauge::with_opts(Opts::new("up", "Application health")).expect("metric up"));

// --- Action breakdown ---
pub static KAFKA_MESSAGES_BY_ACTION: LazyLock<IntCounterVec> = LazyLock::new(|| {
    IntCounterVec::new(
        Opts::new(
            "kafka_messages_by_action_total",
            "Kafka messages by action type",
        ),
        &["action"],
    )
    .expect("metric kafka_messages_by_action_total")
});

pub fn register_metrics() {
    let r = &*REGISTRY;
    r.register(Box::new(KAFKA_MESSAGES_RECEIVED.clone()))
        .unwrap();
    r.register(Box::new(KAFKA_PARSE_ERRORS.clone())).unwrap();
    r.register(Box::new(KAFKA_PROCESS_DURATION.clone())).unwrap();
    r.register(Box::new(BATCH_EVENTS_SENT.clone())).unwrap();
    r.register(Box::new(BATCH_CHANNEL_FULL_DROPPED.clone()))
        .unwrap();
    r.register(Box::new(BATCH_BUFFER_SIZE.clone())).unwrap();
    r.register(Box::new(BATCH_FLUSHES.clone())).unwrap();
    r.register(Box::new(BATCH_FLUSH_EVENTS.clone())).unwrap();
    r.register(Box::new(BATCH_FLUSH_DURATION.clone())).unwrap();
    r.register(Box::new(BATCH_FLUSH_ERRORS.clone())).unwrap();
    r.register(Box::new(BATCH_FLUSH_RETRIES.clone())).unwrap();
    r.register(Box::new(DB_WRITE_DURATION.clone())).unwrap();
    r.register(Box::new(APP_UP.clone())).unwrap();
    r.register(Box::new(KAFKA_MESSAGES_BY_ACTION.clone())).unwrap();
}

pub async fn serve_metrics(port: u16) {
    let addr = SocketAddr::from(([0, 0, 0, 0], port));

    let listener = match tokio::net::TcpListener::bind(addr).await {
        Ok(l) => l,
        Err(e) => {
            error!("Failed to bind metrics server on {}: {}", addr, e);
            return;
        }
    };

    info!("Metrics server listening on {}", addr);
    APP_UP.set(1.0);

    loop {
        let (mut stream, _) = match listener.accept().await {
            Ok(s) => s,
            Err(e) => {
                error!("Metrics accept error: {}", e);
                continue;
            }
        };

        tokio::spawn(async move {
            let mut buf = vec![0u8; 1024];
            let _ = stream.read(&mut buf).await;

            let request = String::from_utf8_lossy(&buf);
            let path = request
                .lines()
                .next()
                .unwrap_or("")
                .split_whitespace()
                .nth(1)
                .unwrap_or("/");

            let response_body = if path == "/metrics" {
                let encoder = TextEncoder::new();
                let metric_families = REGISTRY.gather();
                let mut buffer = Vec::new();
                encoder.encode(&metric_families, &mut buffer).unwrap();
                buffer
            } else {
                b"Available endpoints:\n  GET /metrics\n".to_vec()
            };

            let status = if path == "/metrics" {
                "200 OK"
            } else {
                "404 Not Found"
            };
            let header = format!(
                "HTTP/1.1 {}\r\nContent-Type: text/plain; version=0.0.4; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                status,
                response_body.len()
            );

            let _ = stream.write_all(header.as_bytes()).await;
            let _ = stream.write_all(&response_body).await;
        });
    }
}
