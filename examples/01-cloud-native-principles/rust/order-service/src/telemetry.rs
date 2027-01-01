//! Logging and OpenTelemetry tracing.
//!
//! Spans leave over OTLP/HTTP to the endpoint in `OTEL_EXPORTER_OTLP_ENDPOINT`
//! (the exporter appends `/v1/traces`). The resource comes from
//! `OTEL_SERVICE_NAME` and `OTEL_RESOURCE_ATTRIBUTES`. Each request gets a
//! server span that continues an incoming W3C `traceparent`, and log lines
//! carry the `trace_id` so Loki entries join Tempo traces in Grafana.

use anyhow::Context as _;
use axum::body::Body;
use axum::http::{Request, Response};
use opentelemetry::global;
use opentelemetry::trace::{Status, TraceContextExt, TracerProvider as _};
use opentelemetry_http::HeaderExtractor;
use opentelemetry_otlp::SpanExporter;
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::propagation::TraceContextPropagator;
use opentelemetry_sdk::trace::SdkTracerProvider;
use tracing::Span;
use tracing_opentelemetry::OpenTelemetrySpanExt as _;
use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::util::SubscriberInitExt as _;
use tracing_subscriber::{EnvFilter, fmt};

const SERVICE_NAME: &str = "order-service";

/// Owns the tracer provider so it can be flushed on shutdown.
pub struct Telemetry {
    provider: SdkTracerProvider,
}

impl Telemetry {
    /// Flushes pending spans and stops the exporter.
    ///
    /// The exporter uses a blocking HTTP client, so call this from
    /// `spawn_blocking` rather than directly on an async worker.
    pub fn shutdown(self) {
        if let Err(err) = self.provider.shutdown() {
            eprintln!("telemetry shutdown: {err}");
        }
    }
}

/// Installs the log subscriber and the tracing pipeline.
pub fn init() -> anyhow::Result<Telemetry> {
    global::set_text_map_propagator(TraceContextPropagator::new());

    let mut resource = Resource::builder();
    if std::env::var_os("OTEL_SERVICE_NAME").is_none() {
        resource = resource.with_service_name(SERVICE_NAME);
    }
    let exporter = SpanExporter::builder()
        .with_http()
        .build()
        .context("build the OTLP span exporter")?;
    let provider = SdkTracerProvider::builder()
        .with_batch_exporter(exporter)
        .with_resource(resource.build())
        .build();
    let tracer = provider.tracer(SERVICE_NAME);

    tracing_subscriber::registry()
        .with(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
        .with(
            fmt::layer()
                .with_target(false)
                .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stdout())),
        )
        .with(tracing_opentelemetry::layer().with_tracer(tracer))
        .try_init()
        .context("install the tracing subscriber")?;

    Ok(Telemetry { provider })
}

/// Hex trace id of the current span, or `None` outside a sampled request.
pub fn current_trace_id() -> Option<String> {
    let context = Span::current().context();
    let span = context.span();
    let span_context = span.span_context();
    span_context
        .is_valid()
        .then(|| span_context.trace_id().to_string())
}

/// Starts the server span for a request, continuing an incoming `traceparent`.
pub fn make_request_span(request: &Request<Body>) -> Span {
    let span = tracing::info_span!(
        "request",
        otel.name = %format!("{} {}", request.method(), request.uri().path()),
        otel.kind = "server",
        http.request.method = %request.method(),
        url.path = %request.uri().path(),
        http.response.status_code = tracing::field::Empty,
    );
    let parent = global::get_text_map_propagator(|propagator| {
        propagator.extract(&HeaderExtractor(request.headers()))
    });
    // Fails only when the span was already started, which cannot happen here.
    let _ = span.set_parent(parent);
    span
}

/// Records the response status on the request span and flags server errors.
pub fn record_response(response: &Response<Body>, _latency: std::time::Duration, span: &Span) {
    let status = response.status();
    span.record("http.response.status_code", status.as_u16());
    if status.is_server_error() {
        span.set_status(Status::error(status.to_string()));
    }
}
