//! OpenTelemetry traces over OTLP/HTTP, and W3C trace-context propagation through Kafka headers.
//!
//! The exporter reads `OTEL_EXPORTER_OTLP_ENDPOINT` (`http://lgtm:4318` in compose) and appends
//! `/v1/traces` itself. The service name comes from `OTEL_SERVICE_NAME`, with the name passed to
//! [`init`] as the default, and `OTEL_RESOURCE_ATTRIBUTES` adds further resource attributes.

use std::env;

use opentelemetry::propagation::{Extractor, Injector};
use opentelemetry::trace::{TraceContextExt, TracerProvider as _};
use opentelemetry::{Context, KeyValue, global};
use opentelemetry_otlp::SpanExporter;
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::propagation::TraceContextPropagator;
use opentelemetry_sdk::resource::EnvResourceDetector;
use opentelemetry_sdk::trace::SdkTracerProvider;
use rdkafka::message::{Header, Headers, OwnedHeaders};
use tracing_opentelemetry::OpenTelemetrySpanExt;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, fmt};

/// Header that carries the W3C trace context on each Kafka record.
pub const TRACEPARENT: &str = "traceparent";

#[derive(Debug, thiserror::Error)]
pub enum TelemetryError {
    #[error("could not build the OTLP span exporter: {0}")]
    Exporter(#[from] opentelemetry_otlp::ExporterBuildError),
    #[error("could not install the tracing subscriber: {0}")]
    Subscriber(#[from] tracing_subscriber::util::TryInitError),
}

/// Keeps the tracer provider alive; call [`Telemetry::shutdown`] to flush spans before exit.
#[derive(Debug)]
pub struct Telemetry {
    provider: SdkTracerProvider,
}

impl Telemetry {
    /// Flushes pending spans and stops the exporter. The batch processor runs on its own
    /// thread and the exporter uses a blocking HTTP client, so call this from
    /// `spawn_blocking` rather than directly on an async worker.
    pub fn shutdown(self) {
        if let Err(err) = self.provider.shutdown() {
            eprintln!("telemetry shutdown: {err}");
        }
    }
}

/// Builds the tracer provider: a batch processor feeding an OTLP/HTTP exporter.
pub fn build_provider(default_service_name: &str) -> Result<SdkTracerProvider, TelemetryError> {
    let service_name =
        env::var("OTEL_SERVICE_NAME").unwrap_or_else(|_| default_service_name.to_owned());
    let resource = Resource::builder_empty()
        .with_attribute(KeyValue::new("service.name", service_name))
        .with_detector(Box::new(EnvResourceDetector::new()))
        .build();
    let exporter = SpanExporter::builder().with_http().build()?;
    Ok(SdkTracerProvider::builder()
        .with_resource(resource)
        .with_batch_exporter(exporter)
        .build())
}

/// Installs the W3C propagator, the tracing subscriber (fmt logs plus the OpenTelemetry
/// layer) and the global tracer provider. Call once, at startup.
pub fn init(default_service_name: &str) -> Result<Telemetry, TelemetryError> {
    global::set_text_map_propagator(TraceContextPropagator::new());
    let provider = build_provider(default_service_name)?;
    let tracer = provider.tracer(default_service_name.to_owned());
    global::set_tracer_provider(provider.clone());

    tracing_subscriber::registry()
        .with(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
        .with(fmt::layer().with_ansi(std::io::IsTerminal::is_terminal(&std::io::stdout())))
        .with(tracing_opentelemetry::layer().with_tracer(tracer))
        .try_init()?;
    Ok(Telemetry { provider })
}

/// Trace id of the current tracing span as 32 hex digits, or an empty string outside a
/// sampled span. Log lines carry it so they can be matched to a trace in Grafana.
#[must_use]
pub fn current_trace_id() -> String {
    let context = tracing::Span::current().context();
    let span = context.span();
    let span_context = span.span_context();
    if span_context.is_valid() {
        span_context.trace_id().to_string()
    } else {
        String::new()
    }
}

/// Writes a propagator's output into a list of header entries.
#[derive(Debug, Default)]
struct HeaderCarrier(Vec<(String, String)>);

impl Injector for HeaderCarrier {
    fn set(&mut self, key: &str, value: String) {
        self.0
            .retain(|(existing, _)| !existing.eq_ignore_ascii_case(key));
        self.0.push((key.to_owned(), value));
    }
}

/// Kafka record headers for `context`, carrying its W3C trace context.
#[must_use]
pub fn inject_headers(context: &Context) -> OwnedHeaders {
    let mut carrier = HeaderCarrier::default();
    global::get_text_map_propagator(|propagator| propagator.inject_context(context, &mut carrier));
    carrier
        .0
        .iter()
        .fold(OwnedHeaders::new(), |headers, (key, value)| {
            headers.insert(Header {
                key,
                value: Some(value.as_str()),
            })
        })
}

/// Reads propagation fields out of Kafka record headers.
#[derive(Debug)]
pub struct KafkaHeaderExtractor<'a, H: Headers>(pub &'a H);

impl<H: Headers> Extractor for KafkaHeaderExtractor<'_, H> {
    fn get(&self, key: &str) -> Option<&str> {
        // A record can carry the same key twice; the last one wins, as in the C++ consumers.
        (0..self.0.count())
            .rev()
            .filter_map(|index| self.0.try_get(index))
            .find(|header| header.key.eq_ignore_ascii_case(key))
            .and_then(|header| header.value)
            .and_then(|value| std::str::from_utf8(value).ok())
    }

    fn keys(&self) -> Vec<&str> {
        (0..self.0.count())
            .filter_map(|index| self.0.try_get(index))
            .map(|header| header.key)
            .collect()
    }
}

/// The remote parent context carried by a record's headers. A record without a valid
/// `traceparent` yields a context with no parent, so the consumer span becomes a new root.
#[must_use]
pub fn extract_context<H: Headers>(headers: &H) -> Context {
    global::get_text_map_propagator(|propagator| propagator.extract(&KafkaHeaderExtractor(headers)))
}

/// Makes `span` a child of the remote context in `headers`.
pub fn link_to_remote_parent<H: Headers>(span: &tracing::Span, headers: &H) {
    if let Err(err) = span.set_parent(extract_context(headers)) {
        tracing::debug!(%err, "could not attach the remote trace parent");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use opentelemetry::trace::{SpanContext, SpanId, TraceFlags, TraceId, TraceState};

    const TRACE_ID: u128 = 0x4bf9_2f35_77b3_4da6_a3ce_929d_0e0e_4736;
    const SPAN_ID: u64 = 0x00f0_67aa_0ba9_02b7;

    fn remote_context() -> Context {
        Context::new().with_remote_span_context(SpanContext::new(
            TraceId::from(TRACE_ID),
            SpanId::from(SPAN_ID),
            TraceFlags::SAMPLED,
            true,
            TraceState::default(),
        ))
    }

    #[test]
    fn traceparent_survives_kafka_headers() {
        global::set_text_map_propagator(TraceContextPropagator::new());

        let headers = inject_headers(&remote_context());
        // The propagator may add a tracestate header next to traceparent.
        assert_eq!(
            KafkaHeaderExtractor(&headers).get(TRACEPARENT),
            Some("00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01")
        );

        let extracted = extract_context(&headers);
        let span = extracted.span();
        let context = span.span_context();
        assert!(context.is_valid());
        assert!(context.is_remote());
        assert_eq!(context.trace_id(), TraceId::from(TRACE_ID));
        assert_eq!(context.span_id(), SpanId::from(SPAN_ID));
        assert!(context.is_sampled());
    }

    #[test]
    fn missing_traceparent_yields_no_parent() {
        global::set_text_map_propagator(TraceContextPropagator::new());
        let headers = OwnedHeaders::new().insert(Header {
            key: "other",
            value: Some("x"),
        });
        let extracted = extract_context(&headers);
        assert!(!extracted.span().span_context().is_valid());
    }

    #[test]
    fn malformed_traceparent_yields_no_parent() {
        global::set_text_map_propagator(TraceContextPropagator::new());
        let headers = OwnedHeaders::new().insert(Header {
            key: TRACEPARENT,
            value: Some("not-a-traceparent"),
        });
        let extracted = extract_context(&headers);
        assert!(!extracted.span().span_context().is_valid());
    }

    #[test]
    fn last_duplicate_header_wins() {
        let headers = OwnedHeaders::new()
            .insert(Header {
                key: TRACEPARENT,
                value: Some("first"),
            })
            .insert(Header {
                key: TRACEPARENT,
                value: Some("second"),
            });
        assert_eq!(
            KafkaHeaderExtractor(&headers).get(TRACEPARENT),
            Some("second")
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn provider_builds_and_shuts_down_inside_a_runtime() {
        let provider = build_provider("telemetry-test").expect("provider");
        let telemetry = Telemetry { provider };
        tokio::task::spawn_blocking(move || telemetry.shutdown())
            .await
            .expect("shutdown thread");
    }
}
