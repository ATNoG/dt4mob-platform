#[derive(Debug, Clone)]
pub struct MetricsSettings {
    pub port: u16,
}

impl MetricsSettings {
    pub fn from_env() -> Result<Self, std::env::VarError> {
        Ok(Self {
            port: std::env::var("METRICS_PORT")
                .unwrap_or_else(|_| "9090".to_string())
                .parse()
                .unwrap_or(9090),
        })
    }
}
