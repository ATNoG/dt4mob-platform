use std::time::Duration;

use tokio::sync::mpsc;
use tokio::time::interval;
use tracing::{debug, error, info, warn};

use crate::database_engines::timescale_engine_manager::TimescaleDBEngineManager;
use crate::metrics::{
    BATCH_BUFFER_SIZE, BATCH_FLUSH_DURATION, BATCH_FLUSH_ERRORS, BATCH_FLUSH_EVENTS,
    BATCH_FLUSH_RETRIES, BATCH_FLUSHES,
};
use crate::models::ditto_event::DittoEvent;

const MAX_RETRIES: u32 = 3;
const BACKOFF_MS: &[u64] = &[100, 500, 2000];

pub async fn run_batch_writer(
    db_engine: &TimescaleDBEngineManager,
    mut rx: mpsc::Receiver<DittoEvent>,
    batch_size: usize,
    flush_interval_ms: u64,
) {
    let mut buffer: Vec<DittoEvent> = Vec::with_capacity(batch_size);
    let mut tick = interval(Duration::from_millis(flush_interval_ms));

    info!(
        "Batch writer started (batch_size={}, flush_interval={}ms)",
        batch_size, flush_interval_ms
    );

    loop {
        tokio::select! {
            event = rx.recv() => {
                match event {
                    Some(event) => {
                        buffer.push(event);
                        BATCH_BUFFER_SIZE.set(buffer.len() as f64);
                        if buffer.len() >= batch_size {
                            flush(db_engine, &mut buffer).await;
                        }
                    }
                    None => {
                        info!("Channel closed, flushing remaining {} events", buffer.len());
                        flush(db_engine, &mut buffer).await;
                        break;
                    }
                }
            }
            _ = tick.tick() => {
                if !buffer.is_empty() {
                    flush(db_engine, &mut buffer).await;
                }
            }
        }
    }

    info!("Batch writer stopped");
}

async fn flush(db_engine: &TimescaleDBEngineManager, buffer: &mut Vec<DittoEvent>) {
    let events: Vec<DittoEvent> = buffer.drain(..).collect();
    let count = events.len();
    debug!("Flushing batch of {} events", count);

    BATCH_FLUSHES.inc();
    BATCH_FLUSH_EVENTS.inc_by(count as u64);
    BATCH_BUFFER_SIZE.set(buffer.len() as f64);

    let flush_start = std::time::Instant::now();

    for attempt in 0..MAX_RETRIES {
        match db_engine.write_events(&events).await {
            Ok(_) => {
                BATCH_FLUSH_DURATION.observe(flush_start.elapsed().as_secs_f64());
                if attempt > 0 {
                    info!(
                        "Batch of {} events written successfully after {} retries",
                        count, attempt
                    );
                }
                return;
            }
            Err(e) => {
                if attempt < MAX_RETRIES - 1 {
                    let backoff = BACKOFF_MS[attempt as usize];
                    BATCH_FLUSH_RETRIES.inc();
                    warn!(
                        "Batch write failed (attempt {}/{}, backoff {}ms): {}",
                        attempt + 1,
                        MAX_RETRIES,
                        backoff,
                        e
                    );
                    tokio::time::sleep(Duration::from_millis(backoff)).await;
                } else {
                    BATCH_FLUSH_ERRORS.inc();
                    error!(
                        "Batch write failed after {} attempts, dropping {} events: {}",
                        MAX_RETRIES, count, e
                    );
                }
            }
        }
    }
}
